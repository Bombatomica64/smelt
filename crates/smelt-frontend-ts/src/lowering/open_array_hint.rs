//! Array literals, and the lists of rest arguments, contextually typed by a
//! still-generic hint.
//!
//! A generic callee's declared parameter types carry its own type parameters
//! (`function chunk<T>(arr: readonly T[], size: number): T[][]`). An array
//! literal passed there (`chunk([1, 2, 3], 2)`) is lowered with that parameter
//! type as its contextual hint, and adopting the hint wholesale typed the
//! literal `List<T>`. That is a type no value in the CALLER has. TypeScript
//! infers `T = number` from the literal, so the literal is `number[]`.
//!
//! The leaked `T` also broke what came after. HIR type parameters are
//! identified by name, so call-site inference matched the callee's `T`
//! against the identical `T`, bound nothing concrete, and the call result
//! kept the callee's `T[][]`. Codegen then had no binding and erased the whole
//! call (`chunk::<SmeltUnknown>` over a `Vec<SmeltUnknown>`). es-toolkit has
//! this shape 290 times as `List<TypeParam(T)> ← number[]` in the TS7 parity
//! report.
//!
//! # The rule
//!
//! When an array literal adopts a list or tuple hint, every hint position that
//! still mentions a type parameter is filled by the type the elements at that
//! position actually lowered to. For a list hint, that requires all elements
//! to agree on one type. For a tuple hint, each element fills its own slot.
//! Elements that are erased or disagree keep the hint (the earlier
//! behaviour). An empty literal has no evidence and also keeps the hint.
//!
//! Behaviour requirement: unchanged. The elements are the same values and
//! only the static type of the literal changes. Type-preservation
//! requirement: the literal keeps the type its elements prove, so argument
//! inference binds the callee's parameter to the caller's concrete type.
//!
//! An array literal that is an argument, and the list of a call's rest arguments,
//! belong to one call. The type arguments the checker states for it come before
//! the elements, where each element is of the resolved type as it is
//! ([`ModuleBuilder::settle_list_arguments`]).
//!
//! A type parameter in scope where the literal is written fills a position as a
//! concrete type does: `fill([a])` with `a: T` of the caller instantiates the
//! callee at the caller's `T`, which is another parameter than its own. A hint
//! that spells only the caller's `T` is closed and stays: `tsc` rejects an
//! element of another type there (`const xs: T[] = [1]`).

use std::collections::HashMap;

use smelt_hir::{Body, Expr, ExprId, ExprKind, Span, Type, TypeId};

use super::ModuleBuilder;
use super::body_arena::BodyArena;
use super::support::source_spelling;

/// Nesting depth beyond which the type walks below answer conservatively.
const MAX_DEPTH: usize = 16;

impl ModuleBuilder<'_> {
    /// The type an array literal with elements `items` takes under the
    /// list or tuple `hint`, with type-parameter positions filled from the
    /// elements (see the module docs). Any other hint is returned unchanged.
    pub(in crate::lowering) fn fill_open_array_hint(
        &mut self,
        hint: TypeId,
        items: &[ExprId],
        body: &Body,
    ) -> TypeId {
        if items.is_empty() {
            return hint;
        }
        match self.ctx.krate.types.get(hint).cloned() {
            Some(Type::List(hint_item)) => {
                if !self.is_open_position(hint_item) {
                    return hint;
                }
                let Some(&first_item) = items.first() else {
                    return hint;
                };
                let item_tys = items
                    .iter()
                    .map(|item| Self::expr_ty(body, *item))
                    .collect::<Vec<_>>();
                // Absent elements alone (`[null, undefined]`) agree on the
                // union of their absent values.
                let (first, agree) = if item_tys.iter().all(|ty| {
                    self.ctx
                        .krate
                        .types
                        .get(*ty)
                        .is_some_and(Type::is_bare_absent)
                }) {
                    (self.union_of_member_types(&item_tys), true)
                } else {
                    let first = Self::expr_ty(body, first_item);
                    (first, item_tys.iter().all(|ty| *ty == first))
                };
                if agree && first != hint_item && self.fills_open_slot(first) {
                    self.ctx.krate.types.intern(Type::List(first))
                } else {
                    hint
                }
            }
            Some(Type::Tuple(slots)) if slots.len() == items.len() => {
                let filled = slots
                    .iter()
                    .zip(items)
                    .map(|(&slot, &item)| {
                        let item_ty = Self::expr_ty(body, item);
                        if self.is_open_position(slot) && self.fills_open_slot(item_ty) {
                            item_ty
                        } else {
                            slot
                        }
                    })
                    .collect::<Vec<_>>();
                if filled == slots {
                    hint
                } else {
                    self.ctx.krate.types.intern(Type::Tuple(filled))
                }
            }
            _ => hint,
        }
    }

    /// Whether `position` of a hint waits for a type: it spells a type parameter
    /// that no scope around the literal declares.
    fn is_open_position(&mut self, position: TypeId) -> bool {
        let mut params = Vec::new();
        self.collect_type_params(position, &mut params);
        params.into_iter().any(|name| {
            let param = self.ctx.krate.types.intern(Type::TypeParam { name });
            self.type_param_is_out_of_scope(param)
        })
    }

    /// The list a rest parameter of type `rest_ty` receives `items` as, in the
    /// call at `span`: a literal at the parameter's type, whose open positions
    /// the items fill, or the call does ([`Self::settle_list_arguments`]).
    pub(in crate::lowering) fn rest_argument_list(
        &mut self,
        items: Vec<ExprId>,
        rest_ty: TypeId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let ty = self.fill_open_array_hint(rest_ty, &items, body);
        let list = body.push_expr(Expr {
            kind: ExprKind::ListLit(items),
            ty,
            span,
        });
        self.settle_list_arguments(&[rest_ty], &[list], span, body);
        list
    }

    /// Type each array literal among `args` as the call at `span` resolves its
    /// parameter in `params`.
    ///
    /// `fill(s, [1, 2])` on a `Stack<number | null>` passes a `(number |
    /// null)[]`: the elements alone say `number[]`, and an empty literal says
    /// nothing. A literal is a new list, so its type is the call's to choose
    /// wherever each element is of that type as it is.
    pub(in crate::lowering) fn settle_list_arguments(
        &mut self,
        params: &[TypeId],
        args: &[ExprId],
        span: Span,
        body: &mut Body,
    ) {
        for (param, arg) in params.iter().zip(args) {
            if body
                .expr_at(*arg)
                .is_some_and(|value| matches!(value.kind, ExprKind::ListLit(_)))
                && let Some(resolved) = self.resolved_at_call(*param, span)
                && self.literal_enters(*arg, resolved, body)
            {
                self.retype_literal(*arg, resolved, body);
            }
        }
    }

    /// `declared`, a parameter type of the callee, with the callee's type
    /// parameters replaced by the checker's type arguments of the call at
    /// `span`. `None` where one is not known, or `declared` spells none.
    pub(in crate::lowering) fn resolved_at_call(
        &mut self,
        declared: TypeId,
        span: Span,
    ) -> Option<TypeId> {
        let mut open = Vec::new();
        self.collect_type_params(declared, &mut open);
        let instantiation = self
            .ts_facts?
            .instantiation(&self.path, span.start, span.end)
            .filter(|found| !found.overload)?;
        let mut resolved = HashMap::new();
        for param in open {
            let ty = self.ctx.krate.types.intern(Type::TypeParam { name: param });
            if !self.type_param_is_out_of_scope(ty) {
                continue;
            }
            let spelling = source_spelling(&self.ctx.krate, param)?;
            let (_, argument) = instantiation
                .arguments
                .iter()
                .find(|(name, _)| name == spelling)?;
            let bound = self.checker_type_spelled(*argument)?;
            if !self.fills_open_slot(bound) {
                return None;
            }
            resolved.insert(param, bound);
        }
        if resolved.is_empty() {
            return None;
        }
        // A union with a function in it (`((item: T) => unknown) | keyof T`) has
        // no typed storage, which the elements' own type does.
        let ty = self.substitute_type_params(declared, &resolved);
        self.fills_open_slot(ty).then_some(ty)
    }

    /// Whether `expr` can be built at `target`: an array literal whose every
    /// element can, or a value that is of that type as it is.
    fn literal_enters(&self, expr: ExprId, target: TypeId, body: &Body) -> bool {
        let Some(value) = body.expr_at(expr) else {
            return false;
        };
        if let ExprKind::ListLit(items) = &value.kind
            && let Some(Type::List(slot)) = self.ctx.krate.types.get(target)
        {
            return items
                .iter()
                .all(|item| self.literal_enters(*item, *slot, body));
        }
        self.enters_unchanged(value.ty, target)
    }

    /// Give the array literal `expr` the type `target`, and the literals in it
    /// theirs ([`Self::literal_enters`]).
    fn retype_literal(&self, expr: ExprId, target: TypeId, body: &mut Body) {
        let Some(&Type::List(slot)) = self.ctx.krate.types.get(target) else {
            return;
        };
        let Some(value) = body.expr_at_mut(expr) else {
            return;
        };
        let ExprKind::ListLit(items) = &value.kind else {
            return;
        };
        let elements = items.clone();
        value.ty = target;
        for element in elements {
            self.retype_literal(element, slot, body);
        }
    }

    /// Whether a value of type `source` is one of `target` as it is: they are
    /// one type, or `target` is a union or an optional with `source` in it.
    fn enters_unchanged(&self, source: TypeId, target: TypeId) -> bool {
        if source == target {
            return true;
        }
        match (
            self.ctx.krate.types.get(source),
            self.ctx.krate.types.get(target),
        ) {
            (Some(Type::None(absent)), Some(Type::Optional(present, absence))) => {
                absent == absence || self.enters_unchanged(source, *present)
            }
            (Some(Type::Optional(held, absent)), Some(Type::Optional(present, absence))) => {
                absent == absence && self.enters_unchanged(*held, *present)
                    || self.enters_unchanged(source, *present)
            }
            (_, Some(Type::Optional(present, _))) => self.enters_unchanged(source, *present),
            (Some(Type::Union(held)), Some(Type::Union(_))) => {
                held.iter().all(|arm| self.enters_unchanged(*arm, target))
            }
            (_, Some(Type::Union(arms))) => {
                arms.iter().any(|arm| self.enters_unchanged(source, *arm))
            }
            _ => false,
        }
    }

    /// Whether an element's lowered type is evidence for an open hint slot:
    /// it mentions neither `unknown` nor a type parameter of another scope
    /// anywhere. The callee's own parameter in the element means the element
    /// was itself typed from the open hint, so it proves nothing. The caller's
    /// (`fill([a])` in `make<T>(a: T)`) is what TypeScript infers. `never` is
    /// what it infers from no evidence at all (`fill([])`), so it proves
    /// nothing either.
    ///
    /// A function-typed element is not used either. A generic callee whose
    /// type parameter is reachable only through callbacks in a container
    /// (`cbs: ((inner: (v: T) => T) => T)[]`) stays erased in Rust
    /// (`signature_type_params`), and the call boundary has no adapter that
    /// converts a list of concrete closures into erased ones. The literal then
    /// keeps the hint, as before this rule (the `g1_nest_vec_*` cases of the
    /// codegen shape grid).
    fn fills_open_slot(&self, ty: TypeId) -> bool {
        self.type_is_closed(ty, 0) && !self.mentions_function(ty, 0)
    }

    /// Whether `ty` mentions a function type at any depth.
    fn mentions_function(&self, ty: TypeId, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return true;
        }
        let next = depth.saturating_add(1);
        match self.ctx.krate.types.get(ty) {
            Some(Type::Function(_)) | None => true,
            Some(
                Type::List(item) | Type::Set(item) | Type::Optional(item, _) | Type::Future(item),
            ) => self.mentions_function(*item, next),
            Some(Type::Dict(key, value) | Type::JsMap(key, value)) => {
                self.mentions_function(*key, next) || self.mentions_function(*value, next)
            }
            Some(Type::Tuple(items) | Type::Union(items)) => {
                items.iter().any(|item| self.mentions_function(*item, next))
            }
            Some(Type::Class { args, .. }) => {
                args.iter().any(|arg| self.mentions_function(*arg, next))
            }
            Some(_) => false,
        }
    }

    /// Whether `ty` is free, at every depth, of `Unknown`, `never` and of type
    /// parameters no scope around the literal declares.
    fn type_is_closed(&self, ty: TypeId, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let next = depth.saturating_add(1);
        match self.ctx.krate.types.get(ty) {
            None | Some(Type::Unknown | Type::Mapped(_) | Type::Never) => false,
            Some(Type::TypeParam { .. }) => !self.type_param_is_out_of_scope(ty),
            Some(
                Type::List(item) | Type::Set(item) | Type::Optional(item, _) | Type::Future(item),
            ) => self.type_is_closed(*item, next),
            Some(Type::Dict(key, value) | Type::JsMap(key, value)) => {
                self.type_is_closed(*key, next) && self.type_is_closed(*value, next)
            }
            Some(Type::Tuple(items) | Type::Union(items)) => {
                items.iter().all(|item| self.type_is_closed(*item, next))
            }
            Some(Type::Class { args, .. }) => {
                args.iter().all(|arg| self.type_is_closed(*arg, next))
            }
            Some(Type::Function(function)) => {
                function
                    .params
                    .iter()
                    .all(|param| self.type_is_closed(*param, next))
                    && self.type_is_closed(function.return_ty, next)
            }
            Some(_) => true,
        }
    }
}

impl ModuleBuilder<'_> {
    /// The element type of a heterogeneous array literal with no contextual
    /// hint, as the TypeScript 7 checker evaluated it.
    ///
    /// `[1, "1", false]` has no single element type Smelt can join, so it used
    /// to erase (`mixed array literal`), while TypeScript types it
    /// `(string | number | boolean)[]`. The same literal written with that
    /// annotation already lowers to a typed union list, so the checker's
    /// element type is taken as if the source had spelled it. The re-spelling
    /// declines like an annotation does (see `checker_types`). An answer that
    /// still mentions `unknown` is no better than the erasure and is dropped.
    ///
    /// `None` when the elements agree (the ordinary join handles them), when
    /// no checker facts are loaded, or when the checker's type is not an array.
    pub(in crate::lowering) fn checker_mixed_array_item_type(
        &mut self,
        span: oxc::span::Span,
        items: &[ExprId],
        body: &Body,
    ) -> Option<TypeId> {
        let first = Self::expr_ty(body, *items.first()?);
        if items.iter().all(|item| Self::expr_ty(body, *item) == first) {
            return None;
        }
        let lowered = self.checker_binding_type(span.start, span.end)?;
        let Some(&Type::List(item_ty)) = self.ctx.krate.types.get(lowered) else {
            return None;
        };
        (!self.mentions_unknown(item_ty, 0)).then_some(item_ty)
    }

    /// Whether `ty` mentions `Unknown` at any depth.
    fn mentions_unknown(&self, ty: TypeId, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return true;
        }
        let next = depth.saturating_add(1);
        match self.ctx.krate.types.get(ty) {
            None | Some(Type::Unknown) => true,
            Some(
                Type::List(item) | Type::Set(item) | Type::Optional(item, _) | Type::Future(item),
            ) => self.mentions_unknown(*item, next),
            Some(Type::Dict(key, value) | Type::JsMap(key, value)) => {
                self.mentions_unknown(*key, next) || self.mentions_unknown(*value, next)
            }
            Some(Type::Tuple(items) | Type::Union(items)) => {
                items.iter().any(|item| self.mentions_unknown(*item, next))
            }
            Some(Type::Class { args, .. }) => {
                args.iter().any(|arg| self.mentions_unknown(*arg, next))
            }
            Some(Type::Function(function)) => {
                function
                    .params
                    .iter()
                    .any(|param| self.mentions_unknown(*param, next))
                    || self.mentions_unknown(function.return_ty, next)
            }
            Some(_) => false,
        }
    }
}
