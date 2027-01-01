//! Module global slots: top-level bindings that are mutated, or read from a
//! separately lowered item, are lifted to module slots with a lazy initializer.

use super::super::{ConstLiteral, ModuleBuilder};
use super::inner_objects::reaches_inner_object;
use super::slot_types;
use crate::SmeltError;
use crate::context::MutableGlobalRef;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_literal;
use crate::lowering::specialization::StaticWriteTarget;
use crate::module_graph::{awaits, runs_code};
use oxc::ast::ast::{BindingPattern, Declaration, Expression, Program, Statement};
use smelt_hir::{
    Body, Expr, ExprKind, Function, FunctionOwner, Item, Literal, Module, Type, Visibility,
};
use std::collections::HashSet;

impl ModuleBuilder<'_> {
    /// Classify module-level `let`/`var` bindings that are mutated anywhere in
    /// the module and lift each to a [`Item::MutableGlobal`].
    ///
    /// A binding is lifted only when it is reassigned or updated somewhere (the
    /// [`MutatedNameCollector`] scan). Lifted bindings register a HIR item so
    /// reads lower to `GlobalGet` and writes to `GlobalSet`; the item is added
    /// to the module's item list so exported globals are visible cross-module.
    /// A non-literal initializer is recorded as `Pending`. A write through the
    /// binding, at any depth (`x[k] = v`, `x.a.b = v`, `x.list.push(v)`), lifts
    /// it as well: MIR reads each projection out of the cell and stores the
    /// written value back, so a shared handle sees the write where it is and a
    /// value container (a tuple) keeps it (`smelt-mir`, `place_base_local`).
    pub(in crate::lowering) fn collect_mutable_globals(
        &mut self,
        program: &Program<'_>,
        item_reads: &HashSet<String>,
        module: &mut Module,
        errors: &mut Vec<SmeltError>,
    ) {
        let (reassigned, mutated_through, mut mutated_through_nested) =
            Self::collect_mutated_names(program);
        // A binding is module state if it is mutated AT ALL, and a write
        // *through* it counts: `let cache: Record<string, number> = {}` that is
        // only ever `cache[k] = v` is still state that every function shares,
        // and requiring a whole-binding reassignment to lift it would silently
        // leave the write on a module-local copy.
        let mut mutated: HashSet<String> = reassigned
            .into_iter()
            .chain(mutated_through)
            .chain(mutated_through_nested.iter().cloned())
            .collect();
        // A write in the MODULE BODY is module state too once any item body
        // reads the binding: the reader has no module-body local to see the
        // write through, so a folded initializer (or a fabricated default)
        // would answer the value from before the write. `const zs: number[] =
        // []; zs.push(1); const cnt = () => zs.length` printed 0. A binding
        // written and read only by module-body statements keeps its ordinary
        // local, byte-identical to before.
        let (body_reassigned, body_through, body_nested) = Self::collect_all_mutated_names(program);
        let mut body_mutated: HashSet<String> = body_reassigned
            .into_iter()
            .chain(body_through)
            .chain(body_nested.iter().cloned())
            .collect();
        // Another module assigning a binding (a namespace member) is a write
        // no reader of this module sees except through the slot.
        let assigned_elsewhere = self.assigned_elsewhere_names();
        body_mutated.extend(assigned_elsewhere.iter().cloned());
        mutated.extend(assigned_elsewhere);
        //
        // Only a binding WITH an initializer: `let cached: string[];` starts
        // as `undefined`, which the declared type cannot hold, so a slot of
        // that type would have no honest initial value, and lifting it would
        // turn a lowering that works today into the no-initializer blocker.
        // Such a binding keeps its existing path.
        // So is a write to an exported binding: an importer, too, reads it from
        // outside the module body (`export let y = 1; y = 7;`), and the slot of an
        // exported binding runs its initializer there too (`export const z = y + 1;`).
        let initialized = Self::initialized_module_binding_names(program);
        let mut exported = Self::exported_variable_names(program);
        exported.extend(self.specifier_exported_names(program));
        let exported = Self::close_over_initializers(program, exported);
        let lifted_by_body_write = body_mutated
            .iter()
            .filter(|name| item_reads.contains(*name) || exported.contains(*name))
            .filter(|name| initialized.contains(*name))
            .cloned()
            .collect::<HashSet<_>>();
        mutated_through_nested.extend(body_nested.intersection(&lifted_by_body_write).cloned());
        mutated.extend(lifted_by_body_write);
        self.fold_unmutated_module_let_literals(program, &body_mutated, item_reads);
        if mutated.is_empty() {
            return;
        }
        for statement in &program.body {
            match statement {
                Statement::VariableDeclaration(variable) => {
                    self.register_mutable_global_decl(
                        variable,
                        &mutated,
                        &mutated_through_nested,
                        Visibility::Private,
                        module,
                        errors,
                    );
                }
                Statement::ExportDeclaration(export) => {
                    if let Declaration::VariableDeclaration(variable) = &export.declaration {
                        self.register_mutable_global_decl(
                            variable,
                            &mutated,
                            &mutated_through_nested,
                            Visibility::Public,
                            module,
                            errors,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// Lift each module-level binding READ FROM AN ITEM CONTEXT that has no
    /// provably identical folded value to the same module-global slot the
    /// mutable-global family uses.
    ///
    /// The rule is stated over where the binding is read, not over any type
    /// family, class list or library spelling: a binding in `read_in_items`
    /// (see [`Self::collect_item_context_reads`]) that is not already a slot,
    /// an item, or a folded literal/object/collection/regexp is lifted when its
    /// initializer is a real expression. Class instances (every modeled host
    /// class — `Headers`, `URLSearchParams`, `Request`, … — and every user
    /// class), containers, strings built by calls and erased values all take
    /// this one path; the alternative was `module_global_expression`
    /// fabricating the declared type's default.
    ///
    /// # Why a slot, and not the const-inlining path
    ///
    /// A `const` binding normally reaches its use sites by having its
    /// initializer expression CLONED into each of them
    /// (`ModuleBuilder::const_item_expression`), which is what lets a const of
    /// any expression shape cross a module boundary. For a class instance that
    /// is not merely a cost — it is a WRONG VALUE. Every non-primitive in the
    /// generated runtime carries a JavaScript reference identity, so
    ///
    /// ```ts
    /// const headers = new Headers({ "content-type": "text/plain" });
    /// function add() { headers.set("x-extra", "1"); }
    /// function read() { return headers.get("x-extra"); }
    /// ```
    ///
    /// has ONE header list that both functions see. Re-running the initializer
    /// per use site gives each function its own, so the write is invisible to
    /// the read. The const's STORAGE, not its expression, is what has to be
    /// shared — which is exactly what a module-global slot is. A `GlobalGet`
    /// hands back `.borrow().clone()`, and a runtime clone PRESERVES reference
    /// identity (it shares the `Rc` interior; `fresh_copy()` is the separate
    /// seam that mints a new one), so the slot gives the source's single object
    /// with no new mechanism.
    ///
    /// # What it replaces
    ///
    /// Before this pass such a binding was registered only in
    /// `module_globals`, and `ModuleBuilder::module_global_expression`
    /// fabricated the declared type's DEFAULT for it: an empty `DictLit`
    /// wrapped in an `UnknownCast`. That was wrong twice over — the
    /// initializer's value was silently gone, AND the cast was emitted at the
    /// record type rather than at `SmeltUnknown`, so the generated crate did
    /// not even compile (`standards-module-const-host-value.md`, in git history).
    ///
    /// A `let`/`var` that IS mutated has already been lifted by
    /// [`Self::collect_mutable_globals`]; one that is not is a `const` in all
    /// but spelling and lifts here, so the rule does not depend on which
    /// keyword the source used.
    pub(super) fn collect_class_value_globals(
        &mut self,
        program: &Program<'_>,
        read_in_items: &HashSet<String>,
        test_only_reads: &HashSet<String>,
        module: &mut Module,
    ) {
        // An importer reads an export from outside the module body, as an
        // item does. An initializer that runs code makes the value an importer
        // reads observably the ONE evaluation the declaration makes (its
        // effects run once, in source order), so such an export is read
        // through its slot as well.
        let mut read_outside_the_body = read_in_items.clone();
        read_outside_the_body.extend(Self::exported_bindings_running_code(program));
        // A body lowered before a binding's declaration (it stands above it)
        // reads the binding from an item context too, and cannot reach an
        // item the declaration's own statement creates later.
        let read_above = self.collect_reads_above_declarations(program);
        read_outside_the_body.extend(read_above.iter().cloned());
        // The order does not matter: each name is marked on its own.
        read_outside_the_body
            .iter()
            .cloned()
            .chain(Self::exported_variable_names(program))
            .chain(self.specifier_exported_names(program))
            .for_each(|name| self.consts.share_regexp(&name));
        if read_outside_the_body.is_empty() {
            return;
        }
        let (mut identity_observed, inner_reads) = Self::collect_identity_observed_names(program);
        // Another module reads a binding this module exports from a plain
        // declaration (`const x = v; export { x }`, and what
        // `module_graph::export_declarations` leaves in place) through the
        // binding's slot: the importer has no access to this module's folded
        // constants, so the fold does not stand in for the slot.
        let exported_here = self
            .specifier_exported_names(program)
            .into_iter()
            .collect::<HashSet<_>>();
        identity_observed.extend(exported_here.iter().cloned());
        // A read that looks into a folded constant and reaches an object
        // there hands THAT object out (`de.options`).
        let inner_observed = inner_reads
            .into_iter()
            .filter(|read| {
                self.consts
                    .object(&read.name)
                    .is_some_and(|object| reaches_inner_object(object, &read.steps))
            })
            .map(|read| read.name)
            .collect::<HashSet<_>>();
        // The type an exported binding's slot takes when no other pass recorded
        // one is the checker's: specifier and declaration exports alike.
        let exported_any = exported_here
            .union(&Self::exported_variable_names(program))
            .cloned()
            .collect::<HashSet<_>>();
        // Names an item context reaches though they are no item yet: arrow
        // consts lowered to items once their dependencies are (the
        // forward-arrow queue), and ambient `declare` bindings, which resolve
        // through the host.
        let mut later_items = self.forward_arrow_const_names(program);
        later_items.extend(Self::object_namespace_arrow_const_names(program));
        self.retain_capturable_arrow_consts(program, &mut later_items);
        for statement in &program.body {
            if let Statement::VariableDeclaration(variable) = statement
                && variable.declare
            {
                later_items.extend(variable.declarations.iter().flat_map(|declarator| {
                    declarator
                        .id
                        .get_binding_identifiers()
                        .into_iter()
                        .map(|binding| binding.name.to_string())
                }));
            }
        }
        for statement in &program.body {
            match statement {
                Statement::VariableDeclaration(variable) => {
                    self.register_class_value_global_decl(
                        variable,
                        &read_outside_the_body,
                        (&later_items, test_only_reads),
                        (
                            &identity_observed,
                            &inner_observed,
                            &exported_here,
                            &exported_any,
                            &read_above,
                        ),
                        Visibility::Private,
                        module,
                    );
                }
                Statement::ExportDeclaration(export) => {
                    if let Declaration::VariableDeclaration(variable) = &export.declaration {
                        self.register_class_value_global_decl(
                            variable,
                            &read_outside_the_body,
                            (&later_items, test_only_reads),
                            (
                                &identity_observed,
                                &inner_observed,
                                &exported_here,
                                &exported_any,
                                &read_above,
                            ),
                            Visibility::Public,
                            module,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// The exported bindings whose initializer runs code (`export const config
    /// = load()`), by [`runs_code`].
    fn exported_bindings_running_code(program: &Program<'_>) -> Vec<String> {
        Self::exported_declarators(program)
            .into_iter()
            .filter(|declarator| declarator.init.as_ref().is_some_and(runs_code))
            .filter_map(|declarator| declarator.id.get_binding_identifier())
            .map(|binding| binding.name.to_string())
            .collect()
    }

    /// Lift each item-read, unfolded binding in one declaration to a module global.
    ///
    /// Registers the item with a [`smelt_hir::MutableGlobalInit::Pending`]
    /// initializer; the expression is lowered into its own nullary function
    /// item when the module body reaches this same declarator, by the shared
    /// [`Self::lower_pending_mutable_global_init`].
    fn register_class_value_global_decl(
        &mut self,
        decl: &oxc::ast::ast::VariableDeclaration<'_>,
        read_in_items: &HashSet<String>,
        (later_items, test_only_reads): (&HashSet<String>, &HashSet<String>),
        (identity_observed, inner_observed, exported_here, exported_any, read_above): (
            &HashSet<String>,
            &HashSet<String>,
            &HashSet<String>,
            &HashSet<String>,
            &HashSet<String>,
        ),
        visibility: Visibility,
        module: &mut Module,
    ) {
        // An ambient declaration never creates a binding, and its name resolves
        // through the host rather than through a slot of ours.
        if decl.declare {
            return;
        }
        for declarator in &decl.declarations {
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                continue;
            };
            let name = binding.name.as_str();
            // The condition the whole pass turns on: the binding is READ from a
            // hoisted item body, where there is no module-body local to read
            // through. A binding used only in module-body statements keeps its
            // ordinary local and lowers byte-identically to before, which is
            // what confines this change to the shape that was broken.
            if !read_in_items.contains(name) {
                continue;
            }
            // A module lowered earlier reads this binding's slot already
            // (`import_cycles`), so it takes one whatever its shape.
            let span = self.span(binding.span.start, binding.span.end);
            let reserved_ty = self
                .reserved_item(name, span)
                .and_then(|item| self.mutable_global_type(item));
            let reserved = reserved_ty.is_some();
            // Already a mutable global: that pass owns the slot.
            if self.mutable_global_items.contains_key(name) {
                continue;
            }
            // A binding whose name already resolves to some other module item
            // (a function, a class declaration, a const item) is not ours. A type of
            // that name is no value.
            let is_value = |item: &smelt_hir::ItemId| {
                !matches!(
                    self.item_ref(*item),
                    Item::TypeAlias(_) | Item::Interface(_)
                )
            };
            if self.items.get(name).is_some_and(is_value) {
                continue;
            }
            let Some(init) = &declarator.init else {
                continue;
            };
            // A `const` holding a function is that function's item
            // (`forward_arrows`). A `let` or `var` has no item: the item reading
            // it needs the slot, also when nothing assigns it again.
            if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
                && matches!(
                    init,
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                )
            {
                continue;
            }
            // A binding some OTHER const path already lowers is not ours. The
            // regexp path has a slot of its own, which every read shares
            // (`regexp_const_read`).
            //
            // A folded object/array/collection literal is replayed at each
            // item-context read, which is the source's value only while no
            // reader can tell two reads apart. Once the program hands the
            // object out (`return items`, `const alias = items`, `f(items)`,
            // `x === items`; see `collect_identity_observed_names`), or an object
            // inside it (`return items.first`; see `inner_objects`), each read
            // must be the ONE object, so the binding takes a slot and its fold
            // is dropped.
            let folded_aggregate =
                self.consts.object(name).is_some() || self.consts.collection(name).is_some();
            if !reserved
                && (self.consts.regexp(name).is_some()
                    || (self.consts.literal(name).is_some() && !exported_here.contains(name))
                    || (folded_aggregate
                        && !identity_observed.contains(name)
                        && !inner_observed.contains(name)))
            {
                continue;
            }
            // The type `collect_module_globals` already inferred for this
            // binding is the one the slot gets, so the slot and the old
            // fabricated default agree on the type and only the VALUE changes.
            // An exported copy of an import (`export let x = v`) has no
            // recorded type; the slot an importer reads takes its
            // initializer's type, as an unannotated `const` does
            // (`collect_module_globals`). So does an unannotated `let` or `var`
            // whose initializer is no literal (`let a = cond ? 5 : 6`): only a
            // `const` records the inferred type of any initializer, and the
            // other two kinds declare the same one binding, which an item
            // reads exactly as it reads a `const`.
            // An erased inference is the slot's type when the source gives the
            // binding that type: the checker types it `any` or `unknown`, or its
            // annotation names a type Smelt does not model (`typeof globalThis`).
            // Then the value is dynamic and this slot is where it is made once.
            // Otherwise the erasure is only what inference could see before the
            // module's bodies were lowered (`make()` of an unannotated `make`),
            // and the binding is typed by the value it lowers to where its
            // declaration runs (`force_const_identity_slot`).
            let source_erased = self
                .checker_binding_is_dynamic(binding.span.start, binding.span.end)
                || declarator
                    .type_annotation
                    .as_ref()
                    .is_some_and(|annotation| {
                        self.ts_type_to_hir(&annotation.type_annotation)
                            .is_ok_and(|declared| self.type_holds_erasure(declared))
                    });
            let ty = reserved_ty
                .or_else(|| self.module_globals.get(name).copied())
                .or_else(|| {
                    (exported_any.contains(name)
                        || decl.kind != oxc::ast::ast::VariableDeclarationKind::Const)
                        .then(|| self.infer_module_global_literal_type(init, binding).ok())
                        .flatten()
                        .filter(|inferred| {
                            !matches!(self.ctx.krate.types.get(*inferred), Some(Type::Unknown))
                                || source_erased
                        })
                });
            // The initializer can call what no pass has lowered yet. The checker
            // knows its type all the same, and says so when the source makes it
            // `any` or `unknown`.
            let ty = ty.or_else(|| {
                if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const {
                    return None;
                }
                self.checker_binding_type(binding.span.start, binding.span.end)
                    .filter(|checked| {
                        !matches!(self.ctx.krate.types.get(*checked), Some(Type::Unknown))
                    })
                    .or_else(|| {
                        source_erased.then(|| self.unknown_type(NotNewErasure::ErasedUpstream))
                    })
            });
            let Some(ty) = ty else {
                continue;
            };
            // The slot of an object constant holds it at its type once the
            // program hands out the object or one inside it. So does that of an
            // exported literal a body above reads (below), which every reader
            // shared as a typed const item.
            let object_observed = inner_observed.contains(name)
                || (identity_observed.contains(name) && self.consts.object(name).is_some());
            let ty = if !reserved
                && !source_erased
                && (object_observed
                    || (read_above.contains(name) && matches!(visibility, Visibility::Public)))
            {
                self.unerased_slot_type(ty, binding, init)
            } else {
                ty
            };
            // Every binding that reaches here is read from an item context and
            // has neither a folded value nor a slot yet, so the read would have
            // FABRICATED the declared type's default: `{}` for a record whose
            // literal initializer the folder could not fold (`{ k: [zero(),
            // 'a'] }`), `""` for a string built by a call, an empty erased
            // record for a class instance. JavaScript evaluates the initializer
            // ONCE and every reader sees that value, so the rule is stated over
            // nothing but that: the binding becomes a module slot holding its
            // one evaluated value, whatever its type. That subsumes the earlier
            // per-shape lifts (modeled host classes, non-literal containers,
            // erased values, constructed user instances), which were each this
            // rule for one type family.
            //
            // The slot takes the type `collect_module_globals` recorded; an erased
            // (`any`/union) binding's type is the dynamic boundary the source
            // declared, and the slot adds no erasure of its own.
            //
            // One shape keeps its existing path: a `class` expression names a
            // class, not an instance.
            if matches!(init.without_parentheses(), Expression::ClassExpression(_)) {
                continue;
            }
            // A binding only a test module's tests and hooks read (it was a
            // per-test copy until those reads made it module state) takes a
            // slot only when the slot's initializer, which runs in an item
            // context as well, reads module bindings an item context can
            // reach: a slot, an item, or a folded value. A binding that kept a module-body-only
            // path (an erased binding the program calls, a function-valued
            // binding on the function-value path) would be fabricated there:
            // `const first = { run: wrapped }` would hold a default instead of
            // `wrapped`. Such a binding keeps its existing path too. A binding
            // an initializer reads is declared before it, so its decision is
            // already made.
            let reads_unreachable_binding = test_only_reads.contains(name)
                && Self::expression_free_names(init).iter().any(|free| {
                    free != name
                        && self.module_globals.contains_key(free)
                        && self.mutable_global_ref(free).is_none()
                        && !self.items.contains_key(free)
                        && !later_items.contains(free)
                        && self.imports.import_source(free).is_none()
                        && self.consts.literal(free).is_none()
                        && self.consts.object(free).is_none()
                        && self.consts.collection(free).is_none()
                        && self.consts.regexp(free).is_none()
                });
            if reads_unreachable_binding {
                continue;
            }
            // An EXPORTED object/array literal never reaches the fabricating
            // read: the export pass (`const_item_declarations`) lowers it to an
            // item of its own — a function-table namespace whose members are
            // callable items, or a const item — and every read resolves to that
            // item. A written one was already lifted by
            // `register_mutable_global_decl`.
            //
            // Except a read from a body that stands ABOVE the declaration
            // (`collect_reads_above_declarations`): that body is lowered before
            // the export pass reaches the declaration, so the item does not
            // exist yet and the read would fabricate the type's empty default.
            // Rule (ECMA-262): a function body resolves a module binding when it
            // runs, so `readAbove()` called after the module evaluated reads the
            // initialized `{ made: 1 }`, wherever the function stands and
            // whether or not the binding is exported. Such a binding takes the
            // slot a private one takes; its type is the one
            // `collect_module_globals` inferred, unchanged.
            if !reserved
                && !read_above.contains(name)
                && matches!(visibility, Visibility::Public)
                && matches!(
                    init.without_parentheses(),
                    Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                )
            {
                continue;
            }
            if folded_aggregate {
                self.forget_folded_aggregate(name);
            }
            // A module that reads the slot already (`reserved`) reads a `T`.
            let view = if reserved {
                None
            } else {
                self.slot_assertion_view(decl.kind, declarator)
            };
            let ty = if view.is_some() {
                // not a new erasure: the slot holds the operand, which is erased
                self.unknown_type(NotNewErasure::ErasedUpstream)
            } else {
                ty
            };
            let symbol = self.intern_source_name(name);
            let item = self.declare_item(
                name,
                Item::MutableGlobal(smelt_hir::MutableGlobalItem {
                    name: symbol,
                    ty,
                    init: smelt_hir::MutableGlobalInit::Pending,
                    visibility,
                    span,
                }),
            );
            if let Some(asserted) = view {
                self.ctx.assertion_view_slots.insert(item, asserted);
            }
            module.items.push(item);
            self.items.insert(name.to_owned(), item);
            self.mutable_global_items.insert(name.to_owned(), item);
        }
    }

    /// Lift each mutated identifier binding in one declaration to a global.
    fn register_mutable_global_decl(
        &mut self,
        decl: &oxc::ast::ast::VariableDeclaration<'_>,
        mutated: &HashSet<String>,
        mutated_through_nested: &HashSet<String>,
        visibility: Visibility,
        module: &mut Module,
        errors: &mut Vec<SmeltError>,
    ) {
        // An ambient declaration never creates a binding, so there is nothing to
        // lift to a mutable global (see `collect_module_global_decl`).
        if decl.declare {
            return;
        }
        // `var` is treated like `let`. A `const` binding can never be
        // REASSIGNED, but the value it names can still be written THROUGH
        // (`const cache: Record<string, P> = {}; cache[key] = p`, Hono's
        // `patternCache`): JavaScript `const` freezes the binding, not the
        // object. Such a const is module state exactly like a mutated `let`,
        // and the const-item path would have cloned its `{}` initializer into
        // every use site — each write landed on a fresh empty record and every
        // read missed. It is lifted here too; a const that is only read keeps
        // the inline path.
        let is_const = matches!(decl.kind, oxc::ast::ast::VariableDeclarationKind::Const);
        if !matches!(
            decl.kind,
            oxc::ast::ast::VariableDeclarationKind::Let
                | oxc::ast::ast::VariableDeclarationKind::Var
                | oxc::ast::ast::VariableDeclarationKind::Const
        ) {
            return;
        }
        for declarator in &decl.declarations {
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                continue;
            };
            let name = binding.name.as_str();
            // A binding without an initializer, or whose initializer waits,
            // may have its slot already (`declared_slots`).
            let Some(init) = &declarator.init else {
                continue;
            };
            if awaits(init) && self.mutable_global_items.contains_key(name) {
                continue;
            }
            if !mutated.contains(name) {
                continue;
            }
            // Only a const holding a CONTAINER literal is lifted: a const whose
            // initializer is a call or class construction keeps its existing
            // path (`collect_class_value_globals` owns class instances).
            if is_const
                && !matches!(
                    init.without_parentheses(),
                    Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                )
            {
                continue;
            }
            let span = self.span(binding.span.start, binding.span.end);
            // A literal initializer is stored inline. Anything else is an
            // EXPRESSION that has to run, and it cannot be lowered here: this
            // pass runs before imports and function items are resolvable (see
            // `Self::program`), so `let cache: Record<string, RegExp> =
            // createNullObject()` would resolve its callee to an erased import
            // placeholder. The item is registered `Pending` — reads and writes
            // of the binding need it now — and the initializer is lowered when
            // the module body reaches this same declaration.
            let (init_kind, literal_ty) = match self.mutable_global_literal_init(init) {
                Some(literal) => (
                    smelt_hir::MutableGlobalInit::Literal(literal.literal.clone()),
                    Some(literal.ty),
                ),
                None => (smelt_hir::MutableGlobalInit::Pending, None),
            };
            let ty = match (&declarator.type_annotation, literal_ty) {
                (Some(annotation), fallback) => self
                    .ts_type_to_hir(&annotation.type_annotation)
                    .ok()
                    .or(fallback),
                (None, fallback) => fallback,
            };
            // An unannotated container literal (`const conf = { a: 1 }`) has
            // the type `collect_module_globals` already inferred from it, the
            // one every module-body read of the binding sees. Only an erased
            // or missing type is left to the blocker below.
            let ty = ty.or_else(|| {
                self.module_globals.get(name).copied().filter(|recorded| {
                    !matches!(self.ctx.krate.types.get(*recorded), Some(Type::Unknown))
                })
            });
            // A write lands inside the objects of the literal, so its slot
            // holds them at their types too.
            let ty = ty.map(|inferred| {
                if declarator.type_annotation.is_none()
                    && slot_types::holds_members(init)
                    && !self.checker_binding_is_dynamic(binding.span.start, binding.span.end)
                {
                    self.unerased_slot_type(inferred, binding, init)
                } else {
                    inferred
                }
            });
            // The type an earlier module already reads the slot at
            // (`import_cycles`) is the slot's.
            let ty = self
                .reserved_item(name, span)
                .and_then(|item| self.mutable_global_type(item))
                .or(ty)
                .or_else(|| {
                    // An erased answer is no type: the blocker below asks for one.
                    self.checker_binding_type(binding.span.start, binding.span.end)
                        .filter(|checked| {
                            !matches!(self.ctx.krate.types.get(*checked), Some(Type::Unknown))
                        })
                });
            let Some(ty) = ty else {
                // Nothing to infer from and no checker facts: the cell's type
                // is genuinely unknown at this point in the pass order. An
                // honest blocker rather than an erased cell.
                errors.push(SmeltError::unsupported(
                    span,
                    "module-level mutable binding with a non-literal initializer needs an \
                     explicit type annotation",
                ));
                continue;
            };
            // A literal stored inline has the literal's type. In a cell of a
            // wider type (`let v: string | number = "s"`) it is a value of that
            // type, which the initializer lowered against the cell's type
            // makes.
            let init_kind = if literal_ty.is_some_and(|literal| literal != ty) {
                smelt_hir::MutableGlobalInit::Pending
            } else {
                init_kind
            };
            let symbol = self.intern_source_name(name);
            let item = self.declare_item(
                name,
                Item::MutableGlobal(smelt_hir::MutableGlobalItem {
                    name: symbol,
                    ty,
                    init: init_kind,
                    visibility,
                    span,
                }),
            );
            module.items.push(item);
            self.items.insert(name.to_owned(), item);
            self.mutable_global_items.insert(name.to_owned(), item);
            if !is_const {
                self.ctx.reassignable_globals.insert(item);
            }
            if mutated_through_nested.contains(name) {
                self.ctx.nested_written_globals.insert(item);
            }
        }
    }

    /// The bindings of this module that another module assigns
    /// (`HirCtx::assigned_elsewhere`).
    fn assigned_elsewhere_names(&self) -> Vec<String> {
        self.ctx
            .assigned_elsewhere
            .iter()
            .filter(|declared| declared.module == self.module_key)
            .map(|declared| declared.name.clone())
            .collect()
    }

    /// Lower a mutable global's non-literal initializer, once the module body
    /// reaches the binding's own declaration.
    ///
    /// The initializer becomes a synthesized nullary function item returning
    /// the expression, and the global's `init` moves from
    /// [`smelt_hir::MutableGlobalInit::Pending`] to `Initializer(item)`. Going
    /// through a real function item means the expression reaches codegen by the
    /// ordinary function path — MIR assigns it a `FuncId`, the emitter emits its
    /// body — and the cell's lazy initializer only has to call it.
    ///
    /// Called from the declarator-skip site (see
    /// [`Self::is_lifted_global_declarator`]), which is where the binding's own
    /// declaration is recognized and otherwise dropped. Returns `Ok(())` for a
    /// global whose initializer is already a literal, so the caller does not
    /// have to know which kind it is.
    pub(in crate::lowering) fn lower_pending_mutable_global_init(
        &mut self,
        name: &str,
        init: &Expression<'_>,
    ) -> Result<(), SmeltError> {
        // The module body evaluates an initializer that waits
        // (`store_awaited_slot`).
        if awaits(init) {
            return Ok(());
        }
        let Some(item) = self.slot_item(name) else {
            return Ok(());
        };
        let (global_ty, span) = match self.item_ref(item) {
            Item::MutableGlobal(global)
                if matches!(global.init, smelt_hir::MutableGlobalInit::Pending) =>
            {
                (global.ty, global.span)
            }
            _ => return Ok(()),
        };
        let mut init_body = Body::new(None, span);
        // The initializer becomes a SEPARATE function item, so the module
        // body's locals are not in scope inside it — and its `LocalId`s do not
        // even exist in this fresh body, so leaving them registered would make
        // name resolution hand back an id that indexes nothing. An initializer
        // that references a module-body local therefore reports an unresolved
        // name instead of mis-resolving one.
        let value = self.with_empty_lexical_scope(|this| {
            if let Some(&asserted) = this.ctx.assertion_view_slots.get(&item) {
                if let Some(value) = this.asserted_slot_value(init, &mut init_body)? {
                    return Ok(value);
                }
                return this.claim_held_by_slot((item, asserted), init, &mut init_body);
            }
            this.expression_with_hint(init, &mut init_body, Some(global_ty))
        })?;
        init_body.push_stmt(smelt_hir::Stmt::Return(Some(value)));
        let slot_ty = self.mutable_global_type(item).unwrap_or(global_ty);
        self.install_global_initializer(item, name, init_body, slot_ty, span);
        Ok(())
    }

    /// Make `init_body` (a body returning the global's value) mutable global
    /// `item`'s lazy initializer.
    ///
    /// The body becomes a synthesized nullary function item and the global's
    /// `init` becomes `Initializer(item)`. Going through a real function item
    /// means the expression reaches codegen by the ordinary function path —
    /// MIR assigns it a `FuncId`, the emitter emits its body — and the cell's
    /// lazy initializer only has to call it. Shared by module bindings
    /// ([`Self::lower_pending_mutable_global_init`]) and static class fields
    /// (`ModuleBuilder::lower_static_field_initializer`).
    pub(in crate::lowering) fn install_global_initializer(
        &mut self,
        item: smelt_hir::ItemId,
        name: &str,
        init_body: Body,
        global_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
    ) {
        let body_id = self.ctx.krate.push_body(init_body);
        // The synthesized name is derived from the binding and the global's own
        // HIR item index, so two modules' same-named globals get distinct
        // initializers, and is interned exactly so no later name-keyed lookup
        // can collide with a source function.
        //
        // The index, not the module PATH: the path is absolute, so putting it in
        // a symbol both leaked a build-machine filesystem path into every
        // generated crate and made any golden containing the symbol
        // unreproducible outside the directory it was generated in. The item
        // index is unique crate-wide and deterministic for a given program,
        // which is all the disambiguation this needs.
        let index = self.item_number(item);
        let init_name =
            self.intern_synthesized_name(&format!("smelt_global_init__{name}__{index}"));
        let init_item = self.ctx.krate.push_item(Item::Function(Function {
            name: init_name,
            span,
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: Some(0),
            length: None,
            return_ty: global_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        }));
        if let Some(Item::MutableGlobal(global)) = self
            .ctx
            .krate
            .items
            .get_mut(usize::try_from(item.0).unwrap_or(usize::MAX))
        {
            global.init = smelt_hir::MutableGlobalInit::Initializer(init_item);
        }
    }

    /// Evaluate a module slot's expression initializer at its own declaration.
    ///
    /// A slot's cell initializes lazily, on first access. That is the module's
    /// one evaluation, but not necessarily at the source position: a first read
    /// from a function called later would run the initializer then, observing
    /// module state written in between (`let n = 1; const t = { v: f(n) }; n =
    /// 2;` would see `n = 2`) and moving any side effect it has. JavaScript
    /// evaluates the initializer exactly when the declaration executes, and a
    /// correct program cannot read the binding earlier (a `const`/`let` read
    /// before its declaration throws), so touching the slot here makes the lazy
    /// cell's single evaluation happen in source order. The read's value is
    /// discarded.
    ///
    /// A literal-initialized slot has nothing to evaluate and gets no statement.
    /// Only the module body's own declaration reaches here (the declarator is
    /// recognized by its binding span).
    pub(in crate::lowering) fn force_module_slot_init(
        &mut self,
        name: &str,
        binding_span: oxc::span::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        if !self.is_lifted_global_declarator(name, binding_span) {
            return;
        }
        let Some(item) = self.slot_item(name) else {
            return;
        };
        let Item::MutableGlobal(global) = self.item_ref(item) else {
            return;
        };
        if !matches!(global.init, smelt_hir::MutableGlobalInit::Initializer(_)) {
            return;
        }
        // The read is typed UNIT: nothing consumes it, and a unit-typed
        // `GlobalGet` is how Rust codegen knows to emit a bare touch of the
        // lazy cell (`NAME.with(|_| ())`) instead of cloning the slot's value
        // into a typed temporary.
        let span = global.span;
        let ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let read = body.push_expr(Expr {
            kind: ExprKind::GlobalGet { item },
            ty,
            span,
        });
        body.push_stmt_to_block(block, smelt_hir::Stmt::Expr(read));
    }

    /// Accept only a direct number/string/bool literal initializer (through
    /// transparent parenthesis/cast wrappers) for a mutable global.
    fn mutable_global_literal_init(&mut self, expression: &Expression<'_>) -> Option<ConstLiteral> {
        match expression {
            Expression::NumericLiteral(literal) => Some(ConstLiteral {
                literal: Literal::Float(literal.value),
                ty: self.ctx.krate.types.intern(Type::Float),
            }),
            Expression::StringLiteral(literal) => Some(ConstLiteral {
                literal: js_str_literal(literal.value),
                ty: self.ctx.krate.types.intern(Type::String),
            }),
            Expression::BooleanLiteral(literal) => Some(ConstLiteral {
                literal: Literal::Bool(literal.value),
                ty: self.ctx.krate.types.intern(Type::Bool),
            }),
            Expression::ParenthesizedExpression(inner) => {
                self.mutable_global_literal_init(&inner.expression)
            }
            Expression::TSAsExpression(inner) => {
                self.mutable_global_literal_init(&inner.expression)
            }
            Expression::TSSatisfiesExpression(inner) => {
                self.mutable_global_literal_init(&inner.expression)
            }
            Expression::TSNonNullExpression(inner) => {
                self.mutable_global_literal_init(&inner.expression)
            }
            _ => None,
        }
    }

    /// The slot `name` names where it is read: an open `describe` scope's
    /// slot (`testing::suite_slots`), innermost first, else this module's own
    /// slot. A `describe` body's binding shadows a module binding of the same
    /// name, as the callback's scope does in JavaScript.
    fn slot_item(&self, name: &str) -> Option<smelt_hir::ItemId> {
        self.test_plan
            .slot(name)
            .or_else(|| self.mutable_global_items.get(name).copied())
    }

    /// Return the mutable-global HIR item for a name, with the type of its
    /// live value, if it was lifted.
    ///
    /// An open `describe` scope's slot answers first, then this module's own
    /// slot (see [`Self::slot_item`]), then an imported one, which `items`
    /// carries under its local name.
    pub(in crate::lowering) fn mutable_global_ref(&self, name: &str) -> Option<MutableGlobalRef> {
        if let Some(item) = self.slot_item(name) {
            return self
                .mutable_global_type(item)
                .map(|ty| MutableGlobalRef { item, ty });
        }
        let item = self.items.get(name).copied()?;
        self.mutable_global_type(item)
            .map(|ty| MutableGlobalRef { item, ty })
    }

    /// The type of the live value of the mutable global `item`; `None` when
    /// `item` is not a [`Item::MutableGlobal`].
    pub(in crate::lowering) fn mutable_global_type(
        &self,
        item: smelt_hir::ItemId,
    ) -> Option<smelt_hir::TypeId> {
        match self.item_ref(item) {
            Item::MutableGlobal(global) => Some(global.ty),
            _ => None,
        }
    }

    /// The write target for the module-level mutable global `name`, with its
    /// type, when `name` is one.
    pub(in crate::lowering) fn mutable_global_target(
        &self,
        name: &str,
    ) -> Option<StaticWriteTarget> {
        let MutableGlobalRef { item, ty } = self.mutable_global_ref(name)?;
        Some(StaticWriteTarget::Global { item, ty })
    }

    /// Return whether a binding declarator IS the lifted module-level
    /// declaration of a mutable global (same name and binding span).
    pub(in crate::lowering) fn is_lifted_global_declarator(
        &self,
        name: &str,
        binding_span: oxc::span::Span,
    ) -> bool {
        let Some(item) = self.slot_item(name) else {
            return false;
        };
        let Item::MutableGlobal(global_item) = self.item_ref(item) else {
            return false;
        };
        global_item.span.start == binding_span.start && global_item.span.end == binding_span.end
    }
}
