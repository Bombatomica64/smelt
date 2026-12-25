//! Identity slots: the one object a module-level object declaration evaluates
//! to, shared by every value read of it.
//!
//! # The rule
//!
//! `const eo = { code: "eo", ... }` declares ONE object. Every reader that takes
//! the binding as a value (`setDefaultOptions({ locale: eo })`, `x === eo`,
//! `const table = formatters`) gets that same object, so `getDefaultOptions()
//! .locale === eo` holds and a write through one alias is seen through the
//! other. The folded-constant paths (object constants, const items, object
//! namespaces of methods) recreate the literal at each use site instead, which
//! is right for a member read they resolve statically (`eo.code`,
//! `formatters.y(...)`) but makes a value read a fresh object with equal
//! contents: identity comparisons answered `false` and date-fns'
//! `setDefaultOptions` specs failed.
//!
//! A value read therefore resolves through a module slot (`GlobalGet` of an
//! [`smelt_hir::Item::MutableGlobal`]) whose lazy initializer is the very
//! expression the use site used to inline. The slot is keyed by the
//! declaration ([`IdentitySlotKey`]) in the crate-wide context, so the
//! declaring module and every importer, under any alias or re-export, read the
//! same object. Only types with reference identity take a slot; a primitive
//! re-read is indistinguishable from the original.
//!
//! The initializer is side-effect free for an object constant or namespace
//! (static literals and function items), and for a const item it is the
//! initializer the source evaluates once, so evaluating it lazily on first read
//! is the source's single evaluation (a correct program cannot read a `const`
//! before its declaration ran).
//!
//! # Folded collections and regular expressions
//!
//! The same holds for a module-level array or `Set` of literals
//! (`const SEPARATORS = new Set(["-", "_"])`) and a module-level `RegExp`
//! literal (`const PATTERN = /\d+/g`): the source builds each ONCE. Rebuilding
//! it at every read was wrong for identity (a `/g` pattern's `lastIndex` is
//! state the source shares between reads) and costly in exactly the place a
//! constant is hoisted to avoid cost: a set rebuilt per loop iteration, a
//! pattern re-parsed per call.
//!
//! A regex LITERAL inside a function evaluates to a fresh object each time,
//! so it takes a slot only where that freshness is unobservable: consumed
//! directly by a match builtin (`/[a-z]/u.test(c)`), with neither `g` nor `y`,
//! the two flags that give the object `lastIndex` state a match reads or
//! writes. Nothing else can reach the object, so one per literal is the same
//! program — what a hand-written `static RE: LazyLock<Regex>` is.

use super::super::{ConstCollection, ModuleBuilder};
use crate::SmeltError;
use crate::context::{IdentitySlotKey, MutableGlobalRef};
use crate::lowering::state::const_registry::ConstRegexp;
use crate::module_graph::runs_code;
use smelt_hir::{
    Body, Expr, ExprId, ExprKind, Item, ItemId, MutableGlobalInit, Span, Stmt, Type, TypeId,
    Visibility,
};

impl ModuleBuilder<'_> {
    /// Whether a value of `ty` has JavaScript reference identity that a
    /// re-materialized copy would lose: an object, array, tuple, `Set` or `Map`.
    ///
    /// A class type takes a slot only when it renders as a concrete Rust type
    /// (a declared class or interface, or a modelled host class). One the
    /// program does not declare (`IArguments`) is an erased value either way,
    /// and a slot would only add a second erased binding for it.
    ///
    pub(in crate::lowering) fn has_reference_identity(&mut self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(
                Type::Dict(..) | Type::List(..) | Type::Tuple(..) | Type::Set(..) | Type::JsMap(..),
            ) => true,
            Some(Type::Class { name, args }) => {
                let (name, args) = (*name, args.clone());
                self.class_by_symbol(name).is_some()
                    || self.find_interface(name).is_some()
                    || self
                        .json_class_fields(name, &args)
                        .is_some_and(|fields| !fields.is_empty())
                    || self
                        .ctx
                        .krate
                        .symbols
                        .get(name)
                        .is_some_and(|text| smelt_stdlib::typescript_stdlib_class(text).is_some())
            }
            _ => false,
        }
    }

    /// Whether some code can change the value of the module binding `name`
    /// ([`ModuleGraph::changing_bindings`](crate::module_graph::ModuleGraph::changing_bindings)):
    /// a write through it in any module, or a read of it as a whole value. A
    /// member read of such a binding reads its one value; only an unchanging
    /// one may be folded into its readers.
    pub(in crate::lowering) fn binding_may_change(&self, name: &str) -> bool {
        self.ctx
            .module_graph
            .binding_named(&self.module_key, name)
            .is_some_and(|declared| self.ctx.changing_bindings.contains(&declared))
    }

    /// Known gap, for a const ITEM only: a value whose SOURCE annotation holds
    /// an erased part (`export const falsey: unknown[]`, recorded in
    /// `HirCtx::source_erased_consts`) keeps being rebuilt per read.
    /// Its slot's initializer would be one more erased binding than the inline
    /// reads it replaces, which the typedness ratchet forbids; such a value is
    /// therefore not yet `===` to itself across reads. A folded object
    /// constant keeps its slot whatever its metadata type (date-fns' locales).
    ///
    /// Whether `ty` holds `unknown` anywhere in its element, entry, field-less
    /// tuple or function signature types (`unknown[]`, `Record<string,
    /// unknown>`). Bounded so a recursive type terminates.
    pub(in crate::lowering) fn type_holds_erasure(&self, ty: TypeId, depth: usize) -> bool {
        if depth > 8 {
            return false;
        }
        let deeper = |inner: TypeId| self.type_holds_erasure(inner, depth + 1);
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown) => true,
            Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => deeper(*item),
            Some(Type::Dict(key, value) | Type::JsMap(key, value)) => {
                deeper(*key) || deeper(*value)
            }
            Some(Type::Tuple(items) | Type::Union(items)) => items.iter().any(|item| deeper(*item)),
            Some(Type::Function(function)) => {
                function.params.iter().any(|param| deeper(*param)) || deeper(function.return_ty)
            }
            _ => false,
        }
    }

    /// A value read of the module-level collection constant `name`: its shared
    /// slot, else the recreated literal.
    ///
    /// The literal remains for a collection registered without a declaring
    /// site and, as for a const item, for one whose type holds an erased part
    /// (see [`Self::type_holds_erasure`]).
    pub(in crate::lowering) fn const_collection_read(
        &mut self,
        name: &str,
        collection: &ConstCollection,
        span: Span,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        match collection.site {
            Some(site)
                if self.has_reference_identity(collection.ty)
                    && !self.type_holds_erasure(collection.ty, 0) =>
            {
                self.identity_slot_read(
                    IdentitySlotKey::Site(site.file, site.start, site.end),
                    name,
                    Some(collection.ty),
                    span,
                    body,
                    |this, init| Ok(this.const_collection_literal(collection, span, init)),
                )
            }
            _ => Ok(self.const_collection_literal(collection, span, body)),
        }
    }

    /// The collection constant's literal, built in `body`.
    fn const_collection_literal(
        &mut self,
        collection: &ConstCollection,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let items = collection
            .items
            .iter()
            .map(|item| self.const_collection_item_expression(item, span, body))
            .collect::<Vec<_>>();
        let kind = if collection.is_set {
            ExprKind::SetLit(items)
        } else {
            ExprKind::ListLit(items)
        };
        body.push_expr(Expr {
            kind,
            ty: collection.ty,
            span,
        })
    }

    /// A value read of a module-level `RegExp` literal constant: the one
    /// object its declaration builds.
    pub(in crate::lowering) fn regexp_const_read(
        &mut self,
        regexp: ConstRegexp,
        span: Span,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let ConstRegexp {
            pattern,
            flags,
            ty,
            site,
            is_shared: _,
        } = regexp;
        self.identity_slot_read(
            IdentitySlotKey::Site(site.file, site.start, site.end),
            "regexp",
            Some(ty),
            span,
            body,
            |this, init| Ok(this.regexp_value_expression(pattern, flags, span, init)),
        )
    }

    /// Whether `declarator` declares a `RegExp` constant that is read outside
    /// the module body: its slot holds the one object, for the body too.
    pub(in crate::lowering) fn declares_shared_regexp(
        &self,
        declarator: &oxc::ast::ast::VariableDeclarator<'_>,
    ) -> bool {
        let Some(name) = declarator.id.get_binding_identifier() else {
            return false;
        };
        let Some(oxc::ast::ast::Expression::RegExpLiteral(literal)) = &declarator.init else {
            return false;
        };
        self.consts
            .regexp(name.name.as_str())
            .is_some_and(|constant| {
                constant.is_shared
                    && constant.site == self.span(literal.span.start, literal.span.end)
            })
    }

    /// A regex literal consumed directly by a match builtin: one object per
    /// literal when it has no `lastIndex` state (no `g`, no `y`), else the
    /// fresh object the source evaluates (see the module docs).
    pub(in crate::lowering) fn regexp_literal_match_operand(
        &mut self,
        literal: &oxc::ast::ast::RegExpLiteral<'_>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let flags = literal.regex.flags.to_string();
        if flags.contains('g') || flags.contains('y') {
            return self.regexp_literal_expression(literal, body);
        }
        let site = self.span(literal.span.start, literal.span.end);
        let pattern = Self::regex_literal_pattern_text_without_flags(literal);
        let ty = self.regexp_type();
        self.identity_slot_read(
            IdentitySlotKey::Site(site.file, site.start, site.end),
            "regexp",
            Some(ty),
            site,
            body,
            |this, init| Ok(this.regexp_value_expression(pattern, flags, site, init)),
        )
    }

    /// The expression an identity slot's initializer returns, with the body
    /// that holds it, once the initializer is installed.
    ///
    /// A slot is written only by its initializer, so the object every read
    /// returns IS this expression's value: an immutable property fixed by the
    /// expression (a regex's flags) is fixed for each read too.
    pub(in crate::lowering) fn identity_slot_value(&self, item: ItemId) -> Option<(&Body, ExprId)> {
        if !self
            .ctx
            .identity_slots
            .values()
            .any(|slot| slot.item == item)
        {
            return None;
        }
        let items = &self.ctx.krate.items;
        let Item::MutableGlobal(global) = items.get(usize::try_from(item.0).ok()?)? else {
            return None;
        };
        let MutableGlobalInit::Initializer(init) = global.init else {
            return None;
        };
        let Item::Function(function) = items.get(usize::try_from(init.0).ok()?)? else {
            return None;
        };
        let body = self
            .ctx
            .krate
            .bodies
            .get(usize::try_from(function.body?.0).ok()?)?;
        let value = body.stmts.iter().rev().find_map(|stmt| match stmt {
            Stmt::Return(Some(value)) => Some(*value),
            _ => None,
        })?;
        Some((body, value))
    }

    /// Evaluate here, in the module body, the shared object of the exported
    /// constant `binding` when its initializer runs code (`export const o = {
    /// v: tick() }`): the declaration runs that code once, where it stands, and
    /// every later read, in this module or an importer, reads the object it
    /// made. A constant with no such slot, or one whose initializer runs
    /// nothing observable, is left to its first read.
    pub(in crate::lowering) fn force_const_identity_slot(
        &mut self,
        binding: &oxc::ast::ast::BindingIdentifier<'_>,
        init: &oxc::ast::ast::Expression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let name = binding.name.as_str();
        if !runs_code(init) {
            return Ok(());
        }
        let Some(item) = self.items.get(name).copied() else {
            return Ok(());
        };
        let Item::Const(const_item) = self.item_ref(item).clone() else {
            return Ok(());
        };
        let span = self.span(binding.span.start, binding.span.end);
        // The read creates the slot; only the slot is kept.
        let mut scratch = Body::new(None, span);
        self.const_item_value_read(
            name,
            item,
            &const_item,
            binding.span.start,
            binding.span.end,
            &mut scratch,
        )?;
        let Some(slot) = self.ctx.identity_slots.get(&IdentitySlotKey::Item(item)) else {
            return Ok(());
        };
        // A unit-typed read touches the lazy cell without copying its value
        // (`force_module_slot_init`).
        let touch = body.push_expr(Expr {
            kind: ExprKind::GlobalGet { item: slot.item },
            ty: self.ctx.krate.types.intern(Type::UNDEFINED),
            span,
        });
        body.push_stmt_to_block(block, Stmt::Expr(touch));
        Ok(())
    }

    /// Read the object declared at `key` through its shared module slot,
    /// creating the slot (with `build` as its lazy initializer) on first use.
    ///
    /// `build` lowers the declaration's value into the initializer body it is
    /// given; it runs once per crate, not once per read. `ty` is the value's
    /// type when the caller knows it before building; `None` takes the type of
    /// the expression `build` returns.
    pub(in crate::lowering) fn identity_slot_read(
        &mut self,
        key: IdentitySlotKey,
        name: &str,
        ty: Option<TypeId>,
        span: Span,
        body: &mut Body,
        build: impl FnOnce(&mut Self, &mut Body) -> Result<ExprId, SmeltError>,
    ) -> Result<ExprId, SmeltError> {
        let MutableGlobalRef { item, ty: slot_ty } =
            match self.ctx.identity_slots.get(&key).copied() {
                Some(slot) => slot,
                None => self.create_identity_slot(key, name, ty, span, build)?,
            };
        Ok(body.push_expr(Expr {
            kind: ExprKind::GlobalGet { item },
            ty: slot_ty,
            span,
        }))
    }

    /// Register the slot for `key` and install its initializer.
    fn create_identity_slot(
        &mut self,
        key: IdentitySlotKey,
        name: &str,
        ty: Option<TypeId>,
        span: Span,
        build: impl FnOnce(&mut Self, &mut Body) -> Result<ExprId, SmeltError>,
    ) -> Result<MutableGlobalRef, SmeltError> {
        let mut init_body = Body::new(None, span);
        let symbol = self.intern_synthesized_name(&format!("smelt_identity__{name}"));
        // A message about the value (`obj.missing is not a function`) names the
        // binding the source wrote.
        self.ctx.krate.names.record(symbol, name);
        let items_before = self.ctx.krate.items.len();
        let push_slot = |this: &mut Self, slot_ty: TypeId| {
            let item =
                this.ctx
                    .krate
                    .push_item(Item::MutableGlobal(smelt_hir::MutableGlobalItem {
                        name: symbol,
                        ty: slot_ty,
                        init: MutableGlobalInit::Pending,
                        visibility: Visibility::Public,
                        span,
                    }));
            this.ctx
                .identity_slots
                .insert(key, MutableGlobalRef { item, ty: slot_ty });
            item
        };
        // A known type registers the slot before the initializer is built, so
        // a declaration that reads itself as a value (through a nested
        // function) resolves to the slot rather than recursing.
        let (item, value, slot_ty) = if let Some(known_ty) = ty {
            let item = push_slot(self, known_ty);
            (item, build(self, &mut init_body)?, known_ty)
        } else {
            let value = build(self, &mut init_body)?;
            let built_ty = Self::expr_ty(&init_body, value);
            (push_slot(self, built_ty), value, built_ty)
        };
        init_body.push_stmt(Stmt::Return(Some(value)));
        self.install_global_initializer(item, name, init_body, slot_ty, span);
        self.ctx.identity_slot_log.push((key, items_before));
        Ok(MutableGlobalRef { item, ty: slot_ty })
    }
}
