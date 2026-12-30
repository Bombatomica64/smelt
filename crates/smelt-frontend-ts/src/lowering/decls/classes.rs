//! Class declarations and class expressions: the class item, its fields and
//! field initializers, its `extends` clause, and the names given to anonymous and
//! host-shadowing classes.

use crate::SmeltError;
use crate::lowering::js_text::js_str_text;
use crate::lowering::state::class_registry::StaticMethodsInFlight;
use crate::lowering::support::visibility;
use crate::lowering::{ModuleBuilder, specialization};
use oxc::ast::ast::{
    BindingPattern, ClassElement, Expression, MethodDefinitionKind, MethodDefinitionType,
    PropertyDefinitionType, PropertyKey,
};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, CLASS_INDEX_STORE_FIELD, Class, ErasureReason, Expr, ExprKind, Field, FunctionOwner,
    Item, Literal, Type, Visibility,
};
use std::borrow::Cow;
use std::collections::HashSet;

impl ModuleBuilder<'_> {
    /// Build a deterministic synthetic name for an anonymous class expression.
    ///
    /// Anonymous classes have no source identifier, but the rest of the class
    /// lowering pipeline keys every class on a name (the class registry, the interned
    /// `Type::Class` symbol, field/method metadata). The class span start offset
    /// is unique within a module, so `__smelt_anon_class_<offset>` gives a stable,
    /// collision-free name without threading a mutable counter through lowering.
    pub(super) fn anonymous_class_name(
        class: &oxc::ast::ast::Class<'_>,
    ) -> smelt_hir::SynthesizedName {
        smelt_hir::SynthesizedName::new(format!("__smelt_anon_class_{}", class.span.start))
    }

    /// Give a named class EXPRESSION its own type symbol when its name is a
    /// modeled host class.
    ///
    /// A named class expression binds its name only inside the class's own
    /// body, so nothing outside can name it as a type. A modeled host class of
    /// the same spelling, on the other hand, is named by every reference to the
    /// host value — and both would otherwise intern the SAME
    /// `Type::Class { name }`, leaving one type identity standing for two
    /// different Rust types: the emitted struct and the runtime type the host
    /// class lowers to.
    ///
    /// That is not a theoretical clash. es-toolkit's `isBlob`/`isFile` specs
    /// install `globalThis.File = class File extends Blob { .. }`; the class
    /// expression emits a real `File` struct while `new File(..)` in the same
    /// module keeps dispatching on the host override slot, whose native
    /// fallback is a `SmeltBlob`. One shared symbol therefore declared the
    /// struct's constructor result as `SmeltBlob` and the blob fallback as
    /// `File` — seven `error[E0308]`s in the generated crate, with nothing in
    /// the compiler able to tell the two meanings apart.
    ///
    /// So the host keeps the spelling and the class expression takes an
    /// internal symbol, the same way a `describe` callback's class declarations
    /// do (`enter_test_suite_class_scope`). Deliberately NOT applied to a class
    /// DECLARATION: that name IS in the enclosing scope, the source genuinely
    /// shadows the host class, and every reference — including from another
    /// module through an import — must keep resolving to the one symbol.
    fn host_shadowing_class_expression_name(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        class_source_name: &str,
    ) -> Option<smelt_hir::Symbol> {
        if class.r#type != oxc::ast::ast::ClassType::ClassExpression {
            return None;
        }
        // Anonymous expressions already get a collision-free synthetic name;
        // there is no spelling to take away from the host class.
        class.id.as_ref()?;
        // A class expression's name is bound only inside its own body, so it
        // also gives way to an earlier class of the same spelling anywhere in
        // the crate (`function a() { class Box {} }` beside
        // `function b() { return class Box {} }`): one symbol for both would
        // be one Rust type for two classes. The other may be lowered later: a
        // class at the top of its module, whichever module that is, or bound
        // there by a `const`.
        let span = self.span(class.span.start, class.span.end);
        let plain = self.intern_type_name(class_source_name);
        let taken = self.ctx.krate.items.iter().any(|item| {
            matches!(item, Item::Class(lowered) if lowered.name == plain && lowered.span != span)
        }) || (self.classes.in_body()
            && (self.classes.declared_in_module(class_source_name)
                || self.ctx.top_level_type_names.contains(class_source_name)));
        if !taken {
            smelt_stdlib::typescript_stdlib_class(class_source_name)?;
        }
        let internal_name = format!(
            "{class_source_name}SmeltClassExprF{}S{}",
            self.file_id.0, class.span.start,
        );
        // The internal name is the Rust-facing RENDERING; the source spelling
        // stays the recorded original name, because that is what reflection
        // reads. `__smelt_class` and the `instanceof` class registry both go
        // through the original name, and JavaScript answers `File` there — the
        // disambiguation exists for the Rust type system, not for the program.
        // The same expression lowered again keeps its identity; a different
        // declaration whose internal name is somehow taken gets a fresh one.
        if let Some((_, existing)) = self.class_item_lowered_at(span) {
            return Some(existing);
        }
        let base = self
            .intern_synthesized_type_name(&smelt_hir::SynthesizedName::new(internal_name.as_str()));
        let symbol = self.unclaimed_type_symbol(base, &internal_name);
        self.ctx.krate.names.record(symbol, class_source_name);
        self.ctx.local_class_expressions.insert(symbol);
        Some(symbol)
    }

    /// The Rust-facing symbol for a source TYPE name, qualified when the name
    /// is ambiguous across the crate.
    ///
    /// Type identity in HIR is the name symbol: `Type::Class { name }` carries
    /// it and `resolve_method` goes from it back to the class item. Two modules
    /// declaring a type of the same name therefore shared one symbol for two
    /// different types, and every method of the loser reported "unknown class
    /// method" — Hono's two `Node` classes, which stopped the router slice
    /// transpiling. `HirCtx::type_renames` is the crate-wide answer to "is
    /// this name ambiguous, and what is this module's rendering of it",
    /// computed before any module lowers.
    ///
    /// Ambiguity is CROSS-KIND, which is why this is not called
    /// `..._class_name`: the generated Rust puts a class's struct, an
    /// interface's struct, a structural alias's struct and an enum in one type
    /// namespace, so `interface Context` in one module and `class Context<E, P,
    /// I>` in another collide exactly as two classes do — Hono's is the pair
    /// that produced 437 `E0609` (`no field var_index`, because reads of the
    /// interface's field landed on the class struct) and 222 `E0107` (the class
    /// takes three type arguments and the interface none). Every declaration
    /// kind consults this one map, and the declaring module wins for its own
    /// spelling whatever kind it declared.
    ///
    /// Returns `None` for an unambiguous name so it keeps its bare spelling and
    /// every existing golden stays byte-identical. When it does rename, the
    /// SOURCE spelling is recorded as the symbol's original name, exactly as
    /// [`Self::host_shadowing_class_expression_name`] does: `instanceof` and
    /// `__smelt_class` read that, and JavaScript answers `Node` for both
    /// classes. Only the Rust type name differs.
    ///
    /// For an ambiguous name it also answers `Some` for the module whose
    /// rendering IS the bare spelling — the symbol is then the same one
    /// `intern_type_name` would give, so nothing about the emitted crate
    /// changes, but the caller binds the name in this module's own scope. That
    /// binding is the point: without it a reference to the name resolved
    /// through the crate-wide by-name item map, whose entry for an ambiguous
    /// spelling is whichever module registered last, so Hono's trie router
    /// resolved its own `Node<T>` annotation to the reg-exp router's class and
    /// read that class's fields (H61).
    pub(in crate::lowering) fn module_qualified_type_name(
        &mut self,
        class_source_name: &str,
    ) -> Option<smelt_hir::Symbol> {
        let rendered = self
            .ctx
            .type_renames
            .get(&self.module_key)
            .and_then(|renames| renames.get(class_source_name))?
            .clone();
        let symbol = self.ctx.krate.symbols.intern(&rendered);
        self.ctx.krate.names.record(symbol, class_source_name);
        Some(symbol)
    }

    /// Lower a class declaration to HIR.
    ///
    /// Anonymous classes (`class {}` in an expression position) are named with a
    /// deterministic synthetic identifier so they register like a declared class
    /// and can be referenced as a class value; see [`Self::anonymous_class_name`].
    pub(in crate::lowering) fn class_declaration(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.class_declaration_named(class, None, None)
    }

    /// [`Self::class_declaration`] for a class declared in `body`, whose
    /// bindings its members may capture.
    pub(in crate::lowering) fn class_declaration_in(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        body: &Body,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.class_declaration_named(class, None, Some(body))
    }

    /// [`Self::class_declaration`] for a class EXPRESSION that initializes a
    /// binding: `const Foo = class { … }` declares a class named `Foo`.
    ///
    /// That is the name TypeScript infers, and it is what makes `new Foo()`,
    /// `Foo` in type position, `x instanceof Foo` and `extends Foo` resolve
    /// nominally. The name is passed to exactly this call, so a class
    /// expression nested deeper inside the same initializer still takes its
    /// synthetic anonymous name. A class DECLARATION always uses its own
    /// identifier. `enclosing` is the body the class is declared in, if any.
    pub(in crate::lowering) fn class_declaration_named(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        binding_name: Option<&str>,
        enclosing: Option<&Body>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.with_private_names(class, |this| {
            this.declared_class_item(class, binding_name, enclosing)
        })
    }

    /// [`Self::class_declaration_named`], with the private names of the class in
    /// scope.
    fn declared_class_item(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        binding_name: Option<&str>,
        enclosing: Option<&Body>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        // Named classes use their source identifier; anonymous class expressions
        // fall back to a synthetic name so the class still registers and can be
        // referenced as a value. The name is owned here and borrowed as
        // `class_text` for the rest of lowering.
        // A class EXPRESSION initializing a binding is named by that binding
        // (see `class_declaration_named`).
        // An anonymous class's name is minted here, and its symbol says so.
        let mut minted_name = None;
        let class_source_name = self.forced_class_name.take().unwrap_or_else(|| {
            class.id.as_ref().map_or_else(
                || {
                    binding_name.map_or_else(
                        || {
                            let minted = Self::anonymous_class_name(class);
                            let text = minted.as_str().to_owned();
                            minted_name = Some(minted);
                            text
                        },
                        str::to_owned,
                    )
                },
                |id| id.name.to_string(),
            )
        });
        let scoped_or_host_name = self
            .classes
            .scoped_type_name(&class_source_name)
            .or_else(|| self.host_shadowing_class_expression_name(class, &class_source_name));
        // `module_qualified_type_name` changes the class's RUST NAME and
        // nothing else, so the module-local string-keyed metadata below stays
        // under the SOURCE spelling. Every reader of those maps derives its key
        // from the source name — either directly, or through
        // `krate.names.get(symbol)`, which answers the recorded original name —
        // so keying them by the qualified rendering silently missed: a renamed
        // class's own `this.#items.push(v)` stopped finding its field metadata
        // and lowered as an erased dynamic call, which is a wrong answer rather
        // than a blocker. `registry_text` is `Some` only for that case.
        let (class_name, registry_text) = match scoped_or_host_name {
            Some(name) => (name, None),
            None => match self.module_qualified_type_name(&class_source_name) {
                // A renamed class must still answer to its source spelling
                // inside its own module: `new Node()` and a `Node` type
                // annotation both resolve through the scoped type name, and the
                // class item registers under the source name (see the
                // `classes.register` at the end of this function), so binding
                // the two together here is what keeps the module internally
                // consistent while the Rust type is `Node_1`. Deliberately not
                // done for the host-shadowing case above, whose whole point is
                // that the spelling keeps resolving to the HOST class outside
                // the class expression's own body.
                Some(qualified) => {
                    self.classes
                        .bind_scoped_type_name(class_source_name.clone(), qualified);
                    (qualified, Some(class_source_name.clone()))
                }
                None => (
                    match &minted_name {
                        Some(minted) => self.intern_synthesized_type_name(minted),
                        None => self.intern_type_name(&class_source_name),
                    },
                    None,
                ),
            },
        };
        self.name_private_scope(&class_source_name, class_name);
        // A class declared in a function or a test suite has a symbol of its
        // own, and JavaScript still calls it by its source name.
        let shown = self.js_name(&class_source_name);
        if minted_name.is_none() && self.ctx.krate.names.get(class_name) != Some(shown.as_str()) {
            self.ctx.krate.class_js_names.push((class_name, shown));
        }
        let class_name_owned = registry_text.unwrap_or_else(|| {
            self.ctx
                .krate
                .symbols
                .get(class_name)
                .unwrap_or(&class_source_name)
                .to_owned()
        });
        let class_text = class_name_owned.as_str();
        let class_span = self.span(class.span.start, class.span.end);
        // One source declaration is one class item: lowering it again (test
        // setup inlined into each test) answers the item it already has.
        let shell = self.class_shell(&class_source_name, class_span).cloned();
        if shell.is_none()
            && let Some((item, existing)) = self.class_item_lowered_at(class_span)
            && existing == class_name
        {
            self.classes.register(class_source_name, item);
            return Ok(item);
        }
        // One whose decorators the program calls is as the source says.
        let materialized = self
            .materialized_class(&class_source_name)
            .filter(|_| !crate::lowering::decorators::calls_its_decorators(class))
            .cloned();
        if !class.decorators.is_empty() && materialized.is_none() {
            return Err(SmeltError::specialization_required(
                self.span(class.span.start, class.span.end),
                &class_source_name,
            ));
        }
        if materialized.is_some() {
            self.validate_specialization_adapters(self.span(class.span.start, class.span.end))?;
        }
        let statics_depth = self.classes.statics_in_flight_depth();
        let saved_evaluation = self.lowering_evaluation_statics.take();
        let saved_slots = std::mem::take(&mut self.decorated_slots);
        let enclosing_this = self.this_type.clone();
        // Inside its bodies the name is this class, lowered or not. A class with a
        // shell has its name already.
        let outer = shell
            .is_none()
            .then(|| self.classes.enter_class(&class_source_name, class_name));
        let item = self.with_type_parameter_scope(
            class.type_parameters.as_deref(),
            |this, type_params| {
                let class_type_args = type_params
                    .iter()
                    .map(|param| {
                        this.ctx
                            .krate
                            .types
                            .intern(Type::TypeParam { name: param.name })
                    })
                    .collect::<Vec<_>>();
                let class_ty = this.ctx.krate.types.intern(Type::Class {
                    name: class_name,
                    args: class_type_args,
                });
                this.enter_this_type(class_name, &type_params);
                this.decorated_slots = this.decorated_slot_types(class, class_ty)?;
                this.record_receiver_predicates(&class.body.body);
                // `extends` of a per-evaluation class VALUE (`extends B1`,
                // `extends make(2)`) names that class, whose frame the clause
                // evaluates to (`decls::evaluation_statics`).
                let (base, base_args) = match this.heritage_statics_owner(class) {
                    Some(owner) => (Some(owner), Vec::new()),
                    None => this.class_extends_clause(class)?,
                };
                // A subclass of a per-evaluation class is per-evaluation too: each
                // evaluation of the base is a different class, so each evaluation
                // of the subclass extends a different base and inherits that
                // base's statics (`decls::evaluation_statics`, "Subclasses").
                let base_evaluation =
                    base.and_then(|base| this.ctx.evaluation_statics.get(&base).cloned());
                if let Some(base_name) = base {
                    this.classes.set_base(
                        class_text.to_owned(),
                        class_name,
                        base_name,
                        base_args.clone(),
                    );
                }
                let mut fields = Vec::new();
                // A class declared in a function whose static initializers read the
                // function's locals keeps its statics in one frame per evaluation
                // (`decls::evaluation_statics`): its static fields become the
                // frame's fields, its static methods the frame's methods, and each
                // instance carries the frame it was constructed by.
                let mut evaluation = if materialized.is_none() {
                    this.begin_evaluation_statics(
                        class,
                        binding_name,
                        &class_source_name,
                        class_name,
                        &type_params,
                        base_evaluation,
                        enclosing,
                    )
                } else {
                    None
                };
                this.lowering_evaluation_statics.clone_from(&evaluation);
                let mut frame_fields = Vec::new();
                let mut frame_methods = Vec::new();
                if let Some(evaluation) = &evaluation {
                    // The bindings of the enclosing body the members use live
                    // in the frame (`decls::evaluation_statics`, "Captures").
                    for capture in &evaluation.captures {
                        frame_fields.push(Field {
                            name: capture.field,
                            ty: capture.ty,
                            visibility: Visibility::Hidden,
                            optional: false,
                            span: class_span,
                        });
                    }
                    fields.push(Field {
                        name: evaluation.frame_field,
                        ty: evaluation.frame_ty,
                        // Compiler-synthesized, never a source property.
                        visibility: Visibility::Hidden,
                        optional: false,
                        span: class_span,
                    });
                }
                // Methods this class reassigns through `this`, which are carried as
                // function-typed fields instead of inherent methods. Scanned once here
                // because both loops below need it: the field loop converts them, the
                // method loop skips them.
                let assigned_methods = methods_assigned_on_this(&class.body);
                let mut field_initializers = Vec::new();
                let mut constructor = None;
                let mut methods = Vec::new();
                let mut static_methods = Vec::new();
                // Static class constants declared directly in source (`static NAME =
                // <literal>`), as opposed to `static_fields` merged from specialization.
                let mut source_static_fields: Vec<smelt_hir::StaticField> = Vec::new();
                // Source static fields whose initializer is an expression, in
                // declaration order: lowered once the class is registered.
                let mut static_initializers: Vec<(smelt_hir::Symbol, &Expression<'_>)> = Vec::new();
                // `static { .. }` blocks, in declaration order: each runs once
                // when the class definition is evaluated, after the class exists
                // (`Self::lower_static_blocks`). With each, how many static
                // fields stand before it.
                let mut static_blocks: Vec<(usize, &oxc::ast::ast::StaticBlock<'_>)> = Vec::new();
                // Source static fields declared without an initializer, whose
                // storage starts at `undefined`.
                let mut uninitialized_statics: Vec<smelt_hir::Symbol> = Vec::new();
                // Those of them whose declared type does not admit `undefined`
                // (`HirCtx::absent_static_storage`).
                let mut absent_statics: Vec<smelt_hir::Symbol> = Vec::new();
                let mut abstract_methods = Vec::new();
                let mut descriptor_accessors = Vec::new();
                // Accessor descriptors built directly from plain source getters on a
                // non-materialized class. Materialized classes derive their descriptors
                // from the manifest instead (see `merge_materialized_class_descriptors`).
                let mut source_descriptors: Vec<smelt_hir::Descriptor> = Vec::new();
                // Value type declared by a class string/number index signature, if any.
                // Recorded from the `TSIndexSignature` element below and published to the
                // index-value maps after the class is fully lowered.
                let mut class_index_value_ty = None;
                // Arrow-valued fields lowered as methods (`own_method_fields`),
                // with their place among the own fields.
                let mut own_methods = Vec::new();

                for element in &class.body.body {
                    if let ClassElement::MethodDefinition(method) = element
                        && this.ctx.is_own_method(&this.path, method.span.start)
                    {
                        own_methods.push(smelt_hir::OwnMethod {
                            name: this.property_key_symbol(&method.key)?,
                            position: fields.len(),
                        });
                    }
                    match element {
                        // A method this class reassigns through `this` is carried as a
                        // function-typed field rather than as an inherent method, which
                        // cannot be assigned. The field's type is the method's own
                        // signature and its initializer is the method's own body, so a
                        // class that never actually assigns behaves exactly as before.
                        ClassElement::MethodDefinition(method)
                            if !method.r#static
                                && method.kind == MethodDefinitionKind::Method
                                && method.value.body.is_some()
                                && property_key_plain_name(&method.key).is_some_and(|name| {
                                    assigned_methods.contains(name.as_ref())
                                }) =>
                        {
                            let name = this.property_key_symbol(&method.key)?;
                            let ty = this.method_signature_function_type(method)?;
                            field_initializers.push((
                                name,
                                ClassFieldInit::Method(&method.value),
                                ty,
                                this.span(method.span.start, method.span.end),
                            ));
                            fields.push(Field {
                                name,
                                ty,
                                visibility: visibility(method.accessibility),
                                optional: false,
                                span: this.span(method.span.start, method.span.end),
                            });
                        }
                        ClassElement::PropertyDefinition(property) => {
                            if !property.decorators.is_empty() && materialized.is_none() {
                                return Err(SmeltError::specialization_required(
                                    this.span(property.span.start, property.span.end),
                                    class_text,
                                ));
                            }
                            if property.computed && !this.is_resolvable_property_key(&property.key)
                            {
                                return Err(SmeltError::unsupported(
                                    this.span(property.span.start, property.span.end),
                                    "dynamic computed property names are not lowered yet",
                                ));
                            }
                            if property.r#static {
                                if materialized.is_some() {
                                    continue;
                                }
                                if evaluation.is_some() {
                                    frame_fields.push(this.evaluation_static_field(property)?);
                                    continue;
                                }
                                // A `static NAME: T = <literal>` declares a class-level
                                // field resolvable via `Class.NAME` whose value is the
                                // literal; any other initializer is an expression the
                                // class definition evaluates (below).
                                if let Some(static_field) = this.class_static_field(property)? {
                                    source_static_fields.push(static_field);
                                    continue;
                                }
                                // Any other initializer (`static count = compute()`,
                                // `static items: string[] = []`, `static next =
                                // Box.count + 1`, `static f = () => 1`) is evaluated once, when the class
                                // definition runs, with `this` bound to the class:
                                // the field gets storage whose lazy initializer is
                                // that expression, lowered once the class exists.
                                if let Some(value) = &property.value {
                                    let mut static_field = this.class_static_expression_field(
                                        &class_source_name,
                                        property,
                                        value,
                                    )?;
                                    if let Some(ty) =
                                        Self::shell_static_type(shell.as_ref(), static_field.name)
                                    {
                                        static_field.ty = ty;
                                    }
                                    static_initializers.push((static_field.name, value));
                                    source_static_fields.push(static_field);
                                    continue;
                                }
                                // `static x: T;` (or `static x?: T;`): JavaScript
                                // defines the property as `undefined` when the class
                                // definition runs, whatever `T` says. The field is
                                // live storage of `T | undefined`, starting at
                                // `undefined` (`class_uninitialized_static_field`).
                                let (static_field, hides_undefined) =
                                    this.class_uninitialized_static_field(property)?;
                                uninitialized_statics.push(static_field.name);
                                if hides_undefined {
                                    absent_statics.push(static_field.name);
                                }
                                source_static_fields.push(static_field);
                                continue;
                            }
                            let name = this.property_key_symbol(&property.key)?;
                            let mut ty = if let Some(annotation) = &property.type_annotation {
                                this.property_type_in_class(name, |builder| {
                                    builder.ts_type_to_hir(&annotation.type_annotation)
                                })?
                            } else if let Some(ty) = Self::shell_field_type(shell.as_ref(), name)
                                .or_else(|| this.field_type_ahead(class_name, name))
                            {
                                ty
                            } else if this.declaring_class()
                                && let Some(value) = &property.value
                            {
                                this.declared_initializer_type(value, property.key.span())?
                            } else if let Some(value) = &property.value {
                                let mut field_body = Body::new(
                                    None,
                                    this.span(value.span().start, value.span().end),
                                );
                                // In a per-evaluation class the initializer reads
                                // the class's statics through its frame, as the
                                // constructor that runs it does.
                                let frame_binding = this.bind_scratch_evaluation_frame(
                                    &mut field_body,
                                    this.span(value.span().start, value.span().end),
                                );
                                let lowered = this.expression(value, &mut field_body);
                                this.restore_scratch_evaluation_frame(frame_binding);
                                match lowered {
                                    Ok(lowered) => Self::expr_ty(&field_body, lowered),
                                    // The initializer may read what is not
                                    // lowered yet, the class's own statics
                                    // first (`value = Counter.start`: the
                                    // class is bound once its fields are
                                    // typed); then only the checker knows the
                                    // field's type. The constructor lowers the
                                    // initializer itself once the class exists.
                                    Err(error) => {
                                        let key = property.key.span();
                                        this.checker_binding_type(key.start, key.end)
                                            .ok_or(error)?
                                    }
                                }
                            } else if let Some(ty) = this.unwritten_binding_type(property.key.span()) {
                                // The constructor says it, or nothing does.
                                ty
                            } else {
                                return Err(SmeltError::unsupported(
                                    this.span(property.span.start, property.span.end),
                                    "class fields require explicit type annotations",
                                ));
                            };
                            if property.optional {
                                ty = this.field_type_with_optional(ty, true);
                            }
                            let initializer = match &property.value {
                                Some(value) => Some(ClassFieldInit::Expression(value)),
                                None if property.declare
                                    || property.r#type
                                        == PropertyDefinitionType::TSAbstractPropertyDefinition =>
                                {
                                    None
                                }
                                None => Some(ClassFieldInit::Absent),
                            };
                            if let Some(initializer) = initializer {
                                field_initializers.push((
                                    name,
                                    initializer,
                                    ty,
                                    this.span(property.span.start, property.span.end),
                                ));
                            }
                            // A `#name` field is an ECMAScript *private name*, so it is not an
                            // own property of the instance (`obj['#name']` is `undefined`, and
                            // it never shows up in `Object.keys`/`JSON`/a structural compare).
                            // A source `private`/`protected` modifier is only a compile-time
                            // restriction, so such a field stays an ordinary own property.
                            let field_visibility =
                                if matches!(&property.key, PropertyKey::PrivateIdentifier(_)) {
                                    Visibility::Hidden
                                } else {
                                    visibility(property.accessibility)
                                };
                            fields.push(Field {
                                name,
                                ty,
                                visibility: field_visibility,
                                optional: property.optional,
                                span: this.span(property.span.start, property.span.end),
                            });
                        }
                        ClassElement::MethodDefinition(method)
                            if method.kind == MethodDefinitionKind::Get =>
                        {
                            if !method.decorators.is_empty() {
                                if materialized.is_some() {
                                    continue;
                                }
                                return Err(SmeltError::specialization_required(
                                    this.span(method.span.start, method.span.end),
                                    class_text,
                                ));
                            }
                            if method.computed && !this.is_resolvable_property_key(&method.key) {
                                return Err(SmeltError::unsupported(
                                    this.span(method.span.start, method.span.end),
                                    "dynamic computed method names are not lowered yet",
                                ));
                            }
                            if method.r#static {
                                // A static getter lowers in the method pass below,
                                // as a static method `__smelt_get_<name>`.
                                continue;
                            }
                            // A plain source getter (`get x() { … }`) lowers to a `&self`
                            // method plus an accessor descriptor in the second class pass
                            // below, so reads of `obj.x` dispatch to the computed method
                            // instead of a dropped stored field (see the reference-class
                            // spec's finding #3). For a materialized/auto-accessor class
                            // the getter still keeps its backing field.
                            if materialized.is_some() {
                                let name = this.property_key_symbol(&method.key)?;
                                let ty = method
                                    .value
                                    .return_type
                                    .as_ref()
                                    .map(|annotation| {
                                        this.ts_type_to_hir(&annotation.type_annotation)
                                    })
                                    .transpose()?
                                    .or_else(|| this.checker_method_return_type(method))
                                    .unwrap_or_else(|| {
                                        this.erase(ErasureReason::MissingAnnotation)
                                    });
                                fields.push(Field {
                                    // The accessor's backing storage, not a source
                                    // property: it must stay out of every erased view.
                                    visibility: Visibility::Hidden,
                                    name,
                                    ty,
                                    optional: false,
                                    span: this.span(method.span.start, method.span.end),
                                });
                            }
                        }
                        ClassElement::TSIndexSignature(sig) => {
                            // A class string/number index signature `[key: string]: T`
                            // (or `[key: number]: T`) declares a keyed store whose value
                            // type is the statically known `T`. Record `T` here (in the
                            // field-collection pass, before the index-value maps are
                            // published below) so member and computed access can fall
                            // back to it when no declared named field or method matches.
                            // Declared named fields are collected separately and keep
                            // their concrete types; the index value is only the
                            // dynamic-keyed fallback shape, never a replacement for named
                            // members.
                            let value_ty =
                                this.ts_type_to_hir(&sig.type_annotation.type_annotation)?;
                            class_index_value_ty = Some(value_ty);
                        }
                        _ => {}
                    }
                }
                // TypeScript emits parameter properties ahead of the declared
                // ones, wherever the constructor stands, and that is the order
                // of the instance's own keys.
                let mut parameter_properties = Vec::new();
                for element in &class.body.body {
                    let ClassElement::MethodDefinition(method) = element else {
                        continue;
                    };
                    if method.kind != MethodDefinitionKind::Constructor {
                        continue;
                    }
                    for param in &method.value.params.items {
                        // `readonly x` (with no explicit accessibility) is still a
                        // parameter property and declares a public instance field, so a
                        // constructor arg such as `constructor(readonly innerError: Error)`
                        // must produce a field.
                        if param.accessibility.is_none() && !param.readonly {
                            continue;
                        }
                        let BindingPattern::BindingIdentifier(binding) = &param.pattern else {
                            return Err(SmeltError::unsupported(
                                this.span(param.span.start, param.span.end),
                                "destructured constructor parameter properties are not lowered yet",
                            ));
                        };
                        let name = this.intern_source_name(binding.name.as_str());
                        let ty = if let Some(annotation) = &param.type_annotation {
                            this.ts_type_to_hir(&annotation.type_annotation)?
                        } else if this.declaring_class()
                            && let Some(default) = &param.initializer
                        {
                            this.declared_initializer_type(default, binding.span)?
                        } else if let Some(default) = &param.initializer {
                            let mut initializer_body = Body::new(
                                None,
                                this.span(default.span().start, default.span().end),
                            );
                            let value = this.expression(default, &mut initializer_body)?;
                            Self::expr_ty(&initializer_body, value)
                        } else {
                            this.erase(ErasureReason::MissingAnnotation)
                        };
                        // `constructor(public n?: number)` stores `n` whether or
                        // not it was passed, so the field holds `number |
                        // undefined`: the same `Optional` the parameter has. A
                        // defaulted property (`public n = 1`) stores the applied
                        // default and keeps the declared type.
                        let ty = if param.optional {
                            smelt_hir::type_normalize::admit_undefined(
                                &mut this.ctx.krate.types,
                                ty,
                            )
                        } else {
                            ty
                        };
                        parameter_properties.push(Field {
                            name,
                            ty,
                            visibility: visibility(param.accessibility),
                            optional: false,
                            span: this.span(param.span.start, param.span.end),
                        });
                    }
                }
                fields.splice(0..0, parameter_properties);
                let mut static_fields =
                    materialized
                        .as_ref()
                        .map_or_else(Vec::new, |materialized_class| {
                            this.merge_materialized_class_members(
                                materialized_class,
                                &mut fields,
                                class_span,
                            )
                        });
                // Source-declared `static NAME = <literal>` constants extend the
                // materialized set; a materialized value takes precedence when a member
                // is named by both, so only append source statics not already present.
                for static_field in source_static_fields {
                    if !static_fields
                        .iter()
                        .any(|existing| existing.name == static_field.name)
                    {
                        static_fields.push(static_field);
                    }
                }
                // A mutable static is live storage: one module mutable global per
                // field, which every read and write (direct, or through the class
                // used as a value) goes through. A literal initializer is stored
                // inline; an expression one is `Pending` until the class exists.
                // A `readonly` static with an expression initializer gets storage
                // too: it is evaluated once, not folded, and TypeScript rejects
                // every write to it. A `readonly` literal stays a constant.
                for static_field in &mut static_fields {
                    if static_field.storage.is_some() {
                        continue;
                    }
                    let init = match &static_field.value {
                        Some(literal) if static_field.mutable => {
                            smelt_hir::MutableGlobalInit::Literal(literal.clone())
                        }
                        None if static_initializers
                            .iter()
                            .any(|(name, _)| *name == static_field.name) =>
                        {
                            smelt_hir::MutableGlobalInit::Pending
                        }
                        None if uninitialized_statics.contains(&static_field.name) => {
                            smelt_hir::MutableGlobalInit::Literal(Literal::Undefined)
                        }
                        _ => continue,
                    };
                    {
                        let field_text = super::super::support::source_spelling(
                            &this.ctx.krate,
                            static_field.name,
                        )
                        .unwrap_or_default()
                        .to_owned();
                        let symbol =
                            this.intern_source_name(&format!("{class_source_name}_{field_text}"));
                        let storage = this.declare_class_member(Item::MutableGlobal(
                            smelt_hir::MutableGlobalItem {
                                name: symbol,
                                ty: static_field.ty,
                                init,
                                visibility: Visibility::Public,
                                span: static_field.span,
                            },
                        ));
                        if absent_statics.contains(&static_field.name) {
                            this.ctx.absent_static_storage.insert(storage);
                        }
                        static_field.storage = Some(storage);
                    }
                }
                // The mutable statics this class inherits, each behind the
                // accessor pair that makes a write through this class its own
                // (`decls::inherited_statics`). A per-evaluation class keeps
                // them in its statics frame instead.
                if evaluation.is_none() {
                    let (inherited, accessors) = this.inherited_static_fields(
                        &class_source_name,
                        class_name,
                        base,
                        &static_fields,
                        class_span,
                    )?;
                    static_fields.extend(inherited);
                    static_methods.extend(accessors);
                }
                this.classes
                    .push_statics_in_flight(class_source_name.clone(), static_fields.clone());
                let static_method_sigs = this.class_static_method_signatures(&class.body.body)?;
                let static_accessor_sigs =
                    this.class_static_accessor_signatures(&class.body.body)?;
                this.classes
                    .push_static_methods_in_flight(StaticMethodsInFlight {
                        name: class_source_name.clone(),
                        symbol: class_name,
                        methods: static_method_sigs,
                        accessors: static_accessor_sigs,
                    });
                let method_sigs = this.class_method_signatures(&class.body.body)?;
                let generic_methods = this.generic_method_names(&class.body.body)?;
                let mut virtual_method_fields =
                    this.virtual_method_field_names(&class.body.body, class.r#abstract);
                // A generic method with a body is dispatched through the
                // polymorphic class handle (codegen's `class_polymorphism`),
                // never through a `dyn Fn` slot that would erase its own type
                // parameters.
                virtual_method_fields.retain(|name| !generic_methods.contains(name));
                this.add_virtual_class_method_fields(
                    &mut fields,
                    &method_sigs,
                    &virtual_method_fields,
                );
                // The properties a class index signature describes are in a dictionary of
                // their own, a field beside the declared ones: `x[k] = v; x[k]` gives `v`,
                // and a missing key `undefined`. The field is `Hidden`, so it is no property
                // of the object. JavaScript's keys are strings, so a number-keyed signature
                // has a string-keyed store too. A key the program computes may name a
                // declared field, so an access goes through the object seen as a dictionary
                // (`keyed_receiver`), never to this field.
                if let Some(value_ty) = class_index_value_ty {
                    let store_name = this.intern_synthesized_name(CLASS_INDEX_STORE_FIELD);
                    let key_ty = this.ctx.krate.types.intern(Type::String);
                    let store_ty = this.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
                    if !fields.iter().any(|field| field.name == store_name) {
                        fields.push(Field {
                            name: store_name,
                            ty: store_ty,
                            // Compiler-synthesized keyed storage, never a source property.
                            visibility: Visibility::Hidden,
                            optional: false,
                            span: class_span,
                        });
                    }
                }
                this.classes
                    .set_fields(class_text.to_owned(), fields.clone());
                this.classes
                    .set_methods(class_text.to_owned(), method_sigs.clone());
                this.classes
                    .set_generic_methods(class_text.to_owned(), generic_methods);
                if let Some(evaluation) = &mut evaluation {
                    // A subclass frame links to its base frame and shadows each
                    // static it inherits (`evaluation_inherited_fields`).
                    let inherited =
                        this.evaluation_inherited_fields(evaluation, &frame_fields, class_span);
                    frame_fields.extend(inherited);
                    this.ctx.evaluation_statics
                        .insert(evaluation.owner, evaluation.clone());
                    this.lowering_evaluation_statics = Some(evaluation.clone());
                    let frame_sigs = this.evaluation_static_method_signatures(&class.body.body)?;
                    this.classes
                        .set_fields(evaluation.frame_text.clone(), frame_fields.clone());
                    this.classes
                        .set_methods(evaluation.frame_text.clone(), frame_sigs);
                }
                // Publish the class index-signature value type (if any) so member and
                // computed access can resolve keyed reads/writes through it while the
                // class's own method bodies are still being lowered, and so later
                // modules see it too. Named fields resolve first; this is the fallback.
                //
                // It is the type of a keyed read (`T | undefined`) and of an undeclared
                // member read, while declared fields keep their own.
                if let Some(value_ty) = class_index_value_ty {
                    this.classes.set_index_value(class_name, value_ty);
                    this.ctx
                        .class_index_values
                        .write()
                        .insert(class_name, value_ty);
                }
                this.add_overridden_base_method_fields(base, &method_sigs);

                for element in &class.body.body {
                    match element {
                        ClassElement::PropertyDefinition(_) => {}
                        ClassElement::MethodDefinition(method) => {
                            // Already lowered as a function-typed field above, because
                            // this class assigns over it through `this`.
                            if !method.r#static
                                && method.kind == MethodDefinitionKind::Method
                                && method.value.body.is_some()
                                && property_key_plain_name(&method.key)
                                    .is_some_and(|name| assigned_methods.contains(name.as_ref()))
                            {
                                continue;
                            }
                            // An overload declaration has no JavaScript body. TypeScript
                            // validates overload applicability before Smelt runs; when
                            // the class also contains the matching concrete method, only
                            // that runtime implementation becomes HIR.
                            if method.value.body.is_none()
                                && this.class_method_has_implementation(&class.body.body, method)?
                            {
                                continue;
                            }
                            if !method.decorators.is_empty() && materialized.is_none() {
                                return Err(SmeltError::specialization_required(
                                    this.span(method.span.start, method.span.end),
                                    class_text,
                                ));
                            }
                            // Plain source getters AND setters are lowered as class
                            // methods (`__smelt_get_x` / `__smelt_set_x`) and registered
                            // as one accessor descriptor per property name below, which
                            // is what routes `obj.x` and `obj.x = v` to them.
                            if method.computed && !this.is_resolvable_property_key(&method.key) {
                                return Err(SmeltError::unsupported(
                                    this.span(method.span.start, method.span.end),
                                    "dynamic computed method names are not lowered yet",
                                ));
                            }
                            if method.r#static {
                                if materialized.is_some() {
                                    continue;
                                }
                                // A static method is a receiver-free associated
                                // function. A static getter or setter is one too,
                                // named `__smelt_get_<name>` / `__smelt_set_<name>`
                                // (`class_function_impl`); a read or write of
                                // `Class.name` calls it (`static_accessor`).
                                if method.kind != MethodDefinitionKind::Method
                                    && (evaluation.is_some() || method.computed)
                                {
                                    return Err(SmeltError::unsupported(
                                        this.span(method.span.start, method.span.end),
                                        "static accessors of a per-evaluation class or with a computed key are not lowered yet",
                                    ));
                                }
                                if let Some(evaluation) = &evaluation {
                                    // A static method of a per-evaluation class is a
                                    // method of its frame: `this` is the frame.
                                    let item = this.class_function(
                                        &evaluation.frame_text,
                                        evaluation.frame,
                                        evaluation.frame_ty,
                                        method,
                                        false,
                                        &[],
                                    )?;
                                    frame_methods.push(item);
                                    continue;
                                }
                                let item =
                                    this.class_static_function(class_text, class_name, method)?;
                                static_methods.push(item);
                                continue;
                            }
                            if method.r#type == MethodDefinitionType::TSAbstractMethodDefinition
                                && !Self::abstract_method_lowers_as_method(method)
                            {
                                if !matches!(method.kind, MethodDefinitionKind::Method) {
                                    return Err(SmeltError::unsupported(
                                        this.span(method.span.start, method.span.end),
                                        "abstract constructors are not lowered yet",
                                    ));
                                }
                                let sig = this.abstract_class_method_sig(method)?;
                                abstract_methods.push(sig);
                                continue;
                            }
                            if !matches!(
                                method.kind,
                                MethodDefinitionKind::Constructor
                                    | MethodDefinitionKind::Method
                                    | MethodDefinitionKind::Get
                                    | MethodDefinitionKind::Set
                            ) {
                                return Err(SmeltError::unsupported(
                                    this.span(method.span.start, method.span.end),
                                    "getters and setters are not lowered yet",
                                ));
                            }
                            let item = if method.kind == MethodDefinitionKind::Constructor {
                                if constructor.is_some() {
                                    return Err(SmeltError::unsupported(
                                        this.span(method.span.start, method.span.end),
                                        "duplicate constructors are not allowed",
                                    ));
                                }
                                let item = this.class_function(
                                    class_text,
                                    class_name,
                                    class_ty,
                                    method,
                                    true,
                                    &field_initializers,
                                )?;
                                constructor = Some(item);
                                item
                            } else {
                                let item = this.class_function(
                                    class_text,
                                    class_name,
                                    class_ty,
                                    method,
                                    false,
                                    &[],
                                )?;
                                if matches!(
                                    method.kind,
                                    MethodDefinitionKind::Get | MethodDefinitionKind::Set
                                ) {
                                    descriptor_accessors.push((
                                        this.property_key_symbol(&method.key)?,
                                        method.kind,
                                        item,
                                    ));
                                }
                                // Register a source-level accessor descriptor for a plain
                                // getter or setter so member reads dispatch to the
                                // computed method and member WRITES dispatch to the
                                // setter. A property with both accessors is ONE
                                // descriptor carrying both halves, whichever order the
                                // two appear in the class body, because that is what the
                                // read and write emitters look up by property name.
                                if materialized.is_none()
                                    && matches!(
                                        method.kind,
                                        MethodDefinitionKind::Get | MethodDefinitionKind::Set
                                    )
                                {
                                    let name = this.property_key_symbol(&method.key)?;
                                    match method.kind {
                                        MethodDefinitionKind::Get => {
                                            // `Unknown` is interned only when an
                                            // accessor genuinely has no annotation:
                                            // interning it unconditionally would add an
                                            // `Unknown` entry to the type table of every
                                            // crate that declares any class method,
                                            // which flips crate-wide erasure decisions
                                            // (record backing, the erased prelude) for
                                            // code that has no erased value at all.
                                            let read_ty = match method.value.return_type.as_ref() {
                                                Some(annotation) => {
                                                    this.property_type_in_class(name, |builder| {
                                                        builder.ts_type_to_hir(
                                                            &annotation.type_annotation,
                                                        )
                                                    })?
                                                }
                                                None => this.property_type_in_class(
                                                    name,
                                                    |builder| {
                                                        Ok::<_, SmeltError>(
                                                            builder
                                                                .checker_method_return_type(method)
                                                                .unwrap_or_else(|| {
                                                                    builder.erase(ErasureReason::MissingAnnotation)
                                                                }),
                                                        )
                                                    },
                                                )?,
                                            };
                                            if let Some(existing) = source_descriptors
                                                .iter_mut()
                                                .find(|descriptor| descriptor.name == name)
                                            {
                                                existing.read_ty = read_ty;
                                                existing.getter = Some(item);
                                            } else {
                                                source_descriptors.push(smelt_hir::Descriptor {
                                                    name,
                                                    read_ty,
                                                    write_ty: None,
                                                    getter: Some(item),
                                                    setter: None,
                                                    data_descriptor: false,
                                                    is_static: false,
                                                    value_fields: Vec::new(),
                                                });
                                            }
                                        }
                                        MethodDefinitionKind::Set => {
                                            // The written type is the setter's own
                                            // parameter type.
                                            let write_ty = this.setter_value_type(method)?;
                                            if let Some(existing) = source_descriptors
                                                .iter_mut()
                                                .find(|descriptor| descriptor.name == name)
                                            {
                                                existing.write_ty = Some(write_ty);
                                                existing.setter = Some(item);
                                            } else {
                                                source_descriptors.push(smelt_hir::Descriptor {
                                                    name,
                                                    // A set-only property has no getter,
                                                    // so no READ ever dispatches through
                                                    // this descriptor (a getterless
                                                    // descriptor read is an emit error,
                                                    // and JavaScript answers `undefined`
                                                    // for one). The slot mirrors the
                                                    // written type rather than interning
                                                    // `Unknown`, which would add an
                                                    // erased entry to the crate's type
                                                    // table for a value that never
                                                    // exists.
                                                    read_ty: write_ty,
                                                    write_ty: Some(write_ty),
                                                    getter: None,
                                                    setter: Some(item),
                                                    data_descriptor: false,
                                                    is_static: false,
                                                    value_fields: Vec::new(),
                                                });
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                methods.push(item);
                                item
                            };
                            let _ = item;
                        }
                        ClassElement::AccessorProperty(accessor) => {
                            if materialized.is_some() {
                                continue;
                            }
                            if !accessor.decorators.is_empty() {
                                return Err(SmeltError::specialization_required(
                                    this.span(accessor.span.start, accessor.span.end),
                                    class_text,
                                ));
                            }
                            return Err(SmeltError::unsupported(
                                this.span(accessor.span.start, accessor.span.end),
                                "accessor properties are not lowered yet",
                            ));
                        }
                        ClassElement::StaticBlock(block) => {
                            // A class re-created per evaluation runs its
                            // blocks where each evaluation builds its frame
                            // (`evaluation_statics::evaluate_class_statics`).
                            if evaluation.is_none() {
                                let after_fields = (class.body.body.iter())
                                    .take_while(|other| !std::ptr::eq(*other, element))
                                    .filter(|other| {
                                        matches!(other, ClassElement::PropertyDefinition(property)
                                            if property.r#static)
                                    })
                                    .count();
                                static_blocks.push((after_fields, block));
                            }
                        }
                        ClassElement::TSIndexSignature(_) => {
                            // The class index signature's value type is collected in the
                            // field-collection pass above and published to the
                            // index-value maps; nothing further is emitted for the
                            // signature member itself here.
                        }
                    }
                }

                if let Some(materialized_class) = &materialized {
                    let lifted_methods = materialized_class
                        .methods
                        .iter()
                        .filter(|method| {
                            method.binding_mode == smelt_specialize::BindingMode::Instance
                                && this.materialized_callable_needs_lift(&method.callable)
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    for materialized_method in lifted_methods {
                        let method_name = this.intern_source_name(
                            specialization::materialized_member_name(&materialized_method.name),
                        );
                        let lifted = this.lift_materialized_class_callable(
                            &materialized_method.callable,
                            &materialized_method.signature,
                            specialization::materialized_member_name(&materialized_method.name),
                            class_name,
                            class_ty,
                        )?;
                        let original_name = this.intern_synthesized_name(&format!(
                            "__smelt_original_{}",
                            materialized_method.name
                        ));
                        let originals = methods
                            .iter()
                            .copied()
                            .filter(|item| {
                                matches!(
                                    this.item_ref(*item),
                                    Item::Function(function) if function.name == method_name
                                )
                            })
                            .collect::<Vec<_>>();
                        for original in originals {
                            let index = usize::try_from(original.0).unwrap_or(usize::MAX);
                            if let Some(Item::Function(function)) =
                                this.ctx.krate.items.get_mut(index)
                            {
                                function.name = original_name;
                                function.owner = FunctionOwner::ClassMethod {
                                    class: class_name,
                                    method: original_name,
                                };
                            }
                        }
                        methods.push(lifted);
                    }
                }

                if constructor.is_none() {
                    constructor = Some(this.synthesize_default_class_constructor(
                        class_text,
                        class_name,
                        class_ty,
                        base.is_some(),
                        &field_initializers,
                        this.span(class.span.start, class.span.end),
                    )?);
                }
                let mut instance_initializers = Vec::new();
                if let Some(materialized_class) = &materialized {
                    let initializer_signature = smelt_specialize::FunctionSignature {
                        parameters: Vec::new(),
                        // An initializer returns nothing: `undefined`.
                        return_type: smelt_specialize::StaticType::Undefined,
                        is_async: false,
                        throws: false,
                    };
                    for initializer in
                        materialized_class
                            .initializers
                            .iter()
                            .filter(|initializer| {
                                initializer.kind == smelt_specialize::InitializerKind::Instance
                            })
                    {
                        let hidden_name = format!("__smelt_initializer_{}", initializer.order);
                        let item = this.lift_materialized_class_callable(
                            &initializer.callable,
                            &initializer_signature,
                            &hidden_name,
                            class_name,
                            class_ty,
                        )?;
                        // The hidden initializer method's name is minted here.
                        let minted = this.intern_synthesized_name(&hidden_name);
                        if let Some(Item::Function(function)) = usize::try_from(item.0)
                            .ok()
                            .and_then(|index| this.ctx.krate.items.get_mut(index))
                        {
                            function.name = minted;
                            if let FunctionOwner::ClassMethod { class: owner, .. } = function.owner
                            {
                                function.owner = FunctionOwner::ClassMethod {
                                    class: owner,
                                    method: minted,
                                };
                            }
                        }
                        methods.push(item);
                        instance_initializers.push((
                            item,
                            initializer.target_kind.clone(),
                            initializer.target_name.clone(),
                        ));
                    }
                }
                if let Some(constructor) = constructor
                    && !this.declaring_class()
                {
                    this.prepend_materialized_initializer_calls(
                        constructor,
                        &instance_initializers,
                        class_ty,
                        class_span,
                    )?;
                }
                let descriptors = materialized.as_ref().map_or_else(
                    || source_descriptors,
                    |materialized_class| {
                        this.merge_materialized_class_descriptors(
                            materialized_class,
                            &descriptor_accessors,
                            class_span,
                        )
                    },
                );

                let implements = class
                    .implements
                    .iter()
                    .filter_map(|imp| this.implements_reference(imp).transpose())
                    .collect::<Result<Vec<_>, _>>()?;
                this.inject_error_marker_fields(base, class_span, &mut fields);
                let class_item = Item::Class(Box::new(Class {
                    name: class_name,
                    span: this.span(class.span.start, class.span.end),
                    kind: if class.r#abstract {
                        smelt_hir::ClassKind::Abstract
                    } else {
                        smelt_hir::ClassKind::Plain
                    },
                    type_params,
                    base,
                    base_args,
                    fields,
                    static_fields,
                    descriptors,
                    constructor,
                    methods,
                    static_methods,
                    abstract_methods,
                    implements,
                    protocols: Vec::new(),
                    extra_bases: Vec::new(),
                    statics_of: None,
                    own_methods,
                }));
                let item = this.declare_item(&class_source_name, class_item);
                if let Some(evaluation) = &evaluation {
                    this.finish_evaluation_statics(
                        evaluation,
                        frame_fields,
                        frame_methods,
                        class_span,
                    )?;
                }
                Ok((item, static_initializers, static_blocks))
            },
        );
        self.classes.truncate_statics_in_flight(statics_depth);
        self.lowering_evaluation_statics = saved_evaluation;
        self.decorated_slots = saved_slots;
        self.this_type = enclosing_this;
        if let Some(outer) = outer {
            self.classes.restore_name(&class_source_name, outer);
        }
        let (item, static_initializers, static_blocks) = item?;
        self.classes.register(class_source_name.clone(), item);
        if self.declaring_class() {
            return Ok(item);
        }
        self.validate_implements(item)?;
        // A per-evaluation class evaluated once (at module level, outside
        // every loop, extending a class a function returns) keeps its frame
        // in a module global.
        if !self.class_reevaluated(class) {
            self.module_class_frame(item, class, &class_source_name)?;
        }
        for (field, value) in static_initializers {
            self.lower_static_field_initializer(&class_source_name, item, field, value)?;
        }
        self.lower_static_blocks(&class_source_name, item, &static_blocks)?;
        Ok(item)
    }

    /// Declare a class expression and evaluate it: its item, and its statics
    /// frame when each evaluation is another class.
    pub(in crate::lowering) fn evaluated_class_expression(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        body: &mut Body,
    ) -> Result<(smelt_hir::ItemId, Option<smelt_hir::ExprId>), SmeltError> {
        let item = self.class_declaration_in(class, body)?;
        // A per-evaluation class expression evaluates to this evaluation's
        // statics frame, which is the class value (`decls::evaluation_statics`).
        // A named class expression's name is bound only inside its own body.
        let saved_binding = class
            .id
            .as_ref()
            .and_then(|id| self.scope.lookup(id.name.as_str()));
        if let Some(frame) = self.evaluate_class_statics(item, class, body)? {
            if let Some(id) = &class.id {
                match saved_binding {
                    Some(previous) => {
                        self.scope.bind(id.name.to_string(), previous);
                    }
                    None => self.scope.unbind(id.name.as_str()),
                }
            }
            let ty = Self::local_ty(body, frame);
            let value = body.push_expr(Expr {
                kind: ExprKind::Local(frame),
                ty,
                span: self.span(class.span.start, class.span.end),
            });
            return Ok((item, Some(value)));
        }
        Ok((item, None))
    }

    /// What `lower` makes of the class expression `class`. Its name is bound
    /// inside the class only: a class around it of that name keeps it.
    pub(in crate::lowering) fn with_class_name_inside<T>(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        lower: impl FnOnce(&mut Self) -> Result<T, SmeltError>,
    ) -> Result<T, SmeltError> {
        let Some(id) = &class.id else {
            return lower(self);
        };
        let outer = self.classes.outer_class(id.name.as_str());
        let lowered = lower(self);
        if outer.is_class() {
            self.classes.restore_name(id.name.as_str(), outer);
        }
        lowered
    }

    /// Lower a class *expression* used in value position into a class value.
    ///
    /// A class expression (`class Foo {}` or anonymous `class {}` used as an
    /// operand, e.g. an array element `[class {}]`) evaluates to the class
    /// constructor. We lower it through the same [`Self::class_declaration`]
    /// pipeline so the class is registered (fields, methods, constructor, and a
    /// `Type::Class` symbol) exactly like a declared class, then materialize the
    /// class value the same way a bare class-name identifier does
    /// ([`Self::class_value_expression`]).
    pub(in crate::lowering) fn class_expression_value(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.with_class_name_inside(class, |this| {
            this.class_expression_in_its_scope(class, body)
        })
    }

    /// [`Self::class_expression_value`], with the class left under its own name.
    fn class_expression_in_its_scope(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let (item, frame) = self.evaluated_class_expression(class, body)?;
        if let Some(frame) = frame {
            return Ok(frame);
        }
        if !matches!(self.item_ref(item), Item::Class(_)) {
            return Err(SmeltError::unsupported(
                self.span(class.span.start, class.span.end),
                "class expression did not lower to a class item",
            ));
        }
        // The expression's value is the class itself (the constructor), so it
        // lowers exactly like a class name read as a value: an
        // `ExprKind::ClassValue` that `new`, `instanceof` and static reads
        // resolve at run time once it flows through a function return or a
        // binding. Typing it as the class INSTANCE (`Type::Class`) made
        // `const make = () => class {..}` return a default instance, and
        // `new (make())()` threw "value is not a function".
        let registry_name = self
            .classes
            .entries()
            .find(|&(_, registered)| registered == item)
            .map(|(name, _)| name.clone());
        let Some(registry_name) = registry_name else {
            return Err(SmeltError::unsupported(
                self.span(class.span.start, class.span.end),
                "class expression did not register its class",
            ));
        };
        self.class_value_expression(&registry_name, class.span.start, class.span.end, body)
    }

    /// Lower the single supported TypeScript `extends` shape for class declarations.
    pub(in crate::lowering) fn class_extends_clause(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
    ) -> Result<(Option<smelt_hir::Symbol>, Vec<smelt_hir::TypeId>), SmeltError> {
        // Since oxc 0.147 the superclass expression and its type arguments live
        // together on `Class::heritage`.
        let Some(heritage) = &class.heritage else {
            return Ok((None, Vec::new()));
        };
        let super_class = &heritage.expression;
        let name = match super_class {
            Expression::Identifier(identifier) => identifier.name.to_string(),
            Expression::StaticMemberExpression(member) => {
                let Expression::Identifier(object) = &member.object else {
                    return Err(SmeltError::unsupported(
                        self.span(super_class.span().start, super_class.span().end),
                        "class extends currently requires a direct base class identifier or imported namespace member",
                    ));
                };
                if !self.names_import_value(object.name.as_str())
                    && !self.names_import_namespace(object.name.as_str())
                {
                    return Err(SmeltError::unsupported(
                        self.span(super_class.span().start, super_class.span().end),
                        "class extends currently requires a direct base class identifier or imported namespace member",
                    ));
                }
                format!("{}.{}", object.name, member.property.name)
            }
            Expression::CallExpression(_) => {
                return Err(SmeltError::unsupported(
                    self.span(super_class.span().start, super_class.span().end),
                    "a class whose base class is computed by a call is not supported yet, unless the called function declares the class it returns",
                ));
            }
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(super_class.span().start, super_class.span().end),
                    "class extends currently requires a direct base class identifier or imported namespace member",
                ));
            }
        };
        let name = name.as_str();
        // `class X extends Object {}` names the universal root constructor as its
        // base. Every JavaScript class already descends from `Object`, so an
        // explicit `extends Object` contributes no fields, methods, or distinct
        // constructor behavior: the subclass behaves exactly like a base-less
        // class (its instances are still non-plain objects with their own
        // constructor identity). Model it as no declared base rather than
        // requiring an `Object` class item that Smelt does not synthesize. A
        // user-declared class or value import literally named `Object` shadows
        // the global and is handled through the normal declared-base path below.
        if name == "Object" && !self.classes.contains(name) && !self.names_import_value(name) {
            return Ok((None, Vec::new()));
        }
        // A modeled JavaScript host constructor (`Blob`, `File`, `ArrayBuffer`, the
        // boxed primitive wrappers, …) is a legitimate base even though it is not a
        // source-declared class: `smelt_stdlib::host_object` gives it a concrete
        // constructed identity, so `class File extends Blob {}` resolves the same
        // way the error builtins below do. Keying on the shared registry covers modeled
        // host constructors; the error classes and `Date` are listed beside it.
        // `Map` and `Set` are classes of the crate (`container_classes`).
        let allowed_builtin = smelt_stdlib::host_object_by_class(name).is_some()
            || smelt_stdlib::is_error_class_name(name)
            || self.container_base(name).is_some()
            || name == "Date";
        if !allowed_builtin
            && !self.classes.contains(name)
            && !self.names_import_value(name)
            && !name.contains('.')
        {
            return Err(SmeltError::unsupported(
                self.span(super_class.span().start, super_class.span().end),
                format!("base class `{name}` is not declared"),
            ));
        }
        let (base, args) = self.base_class_reference(name, heritage)?;
        Ok((Some(base), args))
    }

    /// The class the clause `heritage`, spelled `name`, extends, and the type
    /// arguments it gives it. The class need not be lowered yet.
    pub(in crate::lowering) fn base_class_reference(
        &mut self,
        name: &str,
        heritage: &oxc::ast::ast::ClassHeritage<'_>,
    ) -> Result<(smelt_hir::Symbol, Vec<smelt_hir::TypeId>), SmeltError> {
        // An `extends` clause names a TYPE, so it resolves like every other type
        // reference in this module: through the module's import aliases and
        // through the crate rename map for a name two modules both declare.
        // Interning the LOCAL spelling instead recorded a base class that no
        // module declares (`import { Hono as HonoBase }` recorded `HonoBase`),
        // so every inherited field and method was silently dropped (`E0609`).
        // The resolution is the identity for a local, unambiguous name, which is
        // why this stays a general rule rather than an alias special case.
        let mut base = self
            .container_base(name)
            .unwrap_or_else(|| self.resolve_type_reference_symbol(name));
        // …and when the name is bound to a class DECLARED UNDER ANOTHER SPELLING,
        // the declaration is what the base chain has to record. An export alias
        // (`class Hono {..}; export { Hono as HonoBase }`) is exactly that: the
        // importing module sees `HonoBase`, no module declares a class of that
        // name, and the type-reference resolution above answers with the bare
        // alias spelling. The class registry knows which declaration the alias
        // is bound to, so the alias resolves to that class's own symbol. This
        // only fires when the resolved symbol is not itself a declared class, so
        // a locally declared or renamed base keeps the resolution above.
        if self.class_by_symbol(base).is_none()
            && let Some(item) = self.classes.item(name)
            && let Item::Class(declared) = self.item_ref(item)
        {
            base = declared.name;
        }
        let mut args = heritage
            .type_arguments
            .as_ref()
            .map(|type_args| {
                type_args
                    .params
                    .iter()
                    .map(|arg| self.ts_type_to_hir(arg))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default();
        // A heritage clause is a type reference and obeys the same rule as any
        // other: trailing type arguments the BASE declares a default for may be
        // omitted (`class Derived extends Slot<boolean>` where the base is
        // `Slot<T, U = string, V = number>` means `extends Slot<boolean, string,
        // number>`). The full list matters here beyond arity: a derived class is
        // monomorphized against `base_args`, so a missing argument leaves the
        // base's own parameter name standing in an inherited member's signature,
        // where nothing declares it. See
        // `ModuleBuilder::type_arguments_with_defaults`.
        if let Some(base_type_params) = self
            .ctx
            .class_type_params
            .get(&base)
            .cloned()
            .or_else(|| self.find_class(base).map(|class| class.type_params.clone()))
            && let Some(completed) = self.type_arguments_with_defaults(&base_type_params, &args)
        {
            args = completed;
        }
        Ok((base, args))
    }
}

/// What a class field's initializer is lowered from.
///
/// A declared field carries a source expression. A method reassigned through
/// `this` (see [`methods_assigned_on_this`]) is lowered as a function-typed
/// field whose initializer is the method's own body, so it needs the function
/// rather than an expression: an inherent Rust method cannot be assigned, and
/// there is no source expression to point at.
#[derive(Clone, Copy)]
pub(in crate::lowering) enum ClassFieldInit<'a> {
    /// A declared field's `= <expr>` initializer.
    Expression(&'a Expression<'a>),
    /// None: the field is defined holding `undefined`.
    Absent,
    /// A reassigned method's own body, lowered as a function value.
    Method(&'a oxc::ast::ast::Function<'a>),
}

/// The plain source spelling of a property key, when it has one.
///
/// Used to match a method against the names collected by
/// [`methods_assigned_on_this`], which are syntactic: a `this.<name> = ...`
/// target is always a static identifier or a string-literal key, so those are
/// the only two spellings that can match. A private name is deliberately
/// excluded -- `this.#m = ...` targets a private slot, not a method member.
fn property_key_plain_name<'a>(key: &'a PropertyKey<'a>) -> Option<Cow<'a, str>> {
    match key {
        PropertyKey::StaticIdentifier(ident) => Some(Cow::Borrowed(ident.name.as_str())),
        PropertyKey::StringLiteral(lit) => Some(js_str_text(lit.value)),
        _ => None,
    }
}

/// Collect the method names a class body reassigns through `this.<name> = ...`.
///
/// JavaScript lets an instance replace one of its own methods at runtime, and
/// Hono's `SmartRouter` does exactly that: it picks a concrete router on the
/// first request and then rewrites its own `match` so later requests skip the
/// selection loop (`smart-router/router.ts`). A Rust inherent method cannot be
/// assigned, so such a member is lowered as a function-typed FIELD initialised
/// to the method's own body instead, which the emitter already knows how to
/// carry (an `Rc<dyn Fn(..)>` field, reassignable, with calls dispatching
/// through it).
///
/// The scan is deliberately syntactic and deliberately narrow: only
/// `this.<name> = ...` inside the class's own body, where the receiver names
/// the class being lowered without any type resolution. Assignment through an
/// instance from outside the class (`instance.method = ...`) needs the
/// receiver's class, which is not knowable from the AST, and stays a named
/// blocker rather than being guessed at. Every member this converts, that
/// general rule would also convert, so the narrow form does not have to be
/// unwound to widen it later.
///
/// Walking continues into nested nodes, so an assignment inside a callback,
/// a loop body or a nested closure in the class body is recorded too.
fn methods_assigned_on_this(body: &oxc::ast::ast::ClassBody<'_>) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut collector = ThisMethodAssignmentCollector { names: &mut names };
    for element in &body.body {
        oxc::ast_visit::Visit::visit_class_element(&mut collector, element);
    }
    names
}

/// AST collector for `this.<name> = ...` writes anywhere in a class body.
struct ThisMethodAssignmentCollector<'names> {
    /// Accumulates each member name assigned through `this`.
    names: &'names mut HashSet<String>,
}

impl<'a> oxc::ast_visit::Visit<'a> for ThisMethodAssignmentCollector<'_> {
    /// Records the member name when an assignment writes through `this`.
    fn visit_assignment_expression(&mut self, assign: &oxc::ast::ast::AssignmentExpression<'a>) {
        if let Some(name) = assignment_target_this_member_name(&assign.left) {
            self.names.insert(name.into_owned());
        }
        oxc::ast_visit::walk::walk_assignment_expression(self, assign);
    }
}

/// Yield the member name of an assignment target of the form `this.<name>`.
///
/// Both the static spelling and a string-literal computed key are recognised,
/// mirroring `assignment_target_host_global_name`. An optional (`this?.x`) or
/// dynamically computed target yields nothing.
fn assignment_target_this_member_name<'a>(
    target: &'a oxc::ast::ast::AssignmentTarget<'a>,
) -> Option<Cow<'a, str>> {
    use oxc::ast::ast::AssignmentTarget;
    let (object, property) = match target {
        AssignmentTarget::StaticMemberExpression(member) if !member.optional => {
            (&member.object, Cow::Borrowed(member.property.name.as_str()))
        }
        AssignmentTarget::ComputedMemberExpression(member) if !member.optional => {
            let Expression::StringLiteral(key) = &member.expression else {
                return None;
            };
            (&member.object, js_str_text(key.value))
        }
        _ => return None,
    };
    matches!(object, Expression::ThisExpression(_)).then_some(property)
}
