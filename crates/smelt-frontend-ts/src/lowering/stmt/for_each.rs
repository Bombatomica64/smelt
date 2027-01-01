//! `forEach` over lists, maps and sets, lowered as a loop over the receiver with the
//! callback body inlined.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::support::arrow_block_statements;
use oxc::ast::ast::{Argument, BindingPattern, Expression, Statement};
use oxc::span::GetSpan;
use smelt_hir::{
    BinOp, Body, DictProjectionOp, ErasureReason, Expr, ExprKind, Literal, LocalDecl, Pattern,
    Stmt, Type,
};

/// What a [`ModuleBuilder::for_each_walk`] walks.
struct ForEachWalk {
    /// The local holding the collection ([`ModuleBuilder::evaluated_once`]).
    source: smelt_hir::LocalId,
    /// Which part of an entry each item is.
    op: DictProjectionOp,
    /// The name of the local that holds an item.
    item_name: smelt_hir::Symbol,
    /// The type of an item.
    item_ty: smelt_hir::TypeId,
    /// The span of the call.
    span: smelt_hir::Span,
    /// The span of the callback's body.
    body_span: smelt_hir::Span,
}

impl ModuleBuilder<'_> {
    /// The loop of a `forEach` over a `Set`, a `Map` or a record: a `for` over
    /// the collection's live iterator, as `for...of` is. `fill` lowers the call
    /// into the loop's block, given the local that holds the current item.
    fn for_each_walk(
        &mut self,
        walk: &ForEachWalk,
        body: &mut Body,
        block: smelt_hir::BlockId,
        fill: impl FnOnce(
            &mut Self,
            smelt_hir::LocalId,
            &mut Body,
            smelt_hir::BlockId,
        ) -> Result<(), SmeltError>,
    ) -> Result<(), SmeltError> {
        let &ForEachWalk {
            source,
            op,
            item_name,
            item_ty,
            span,
            body_span,
        } = walk;
        let collection = body.push_expr(Expr {
            kind: ExprKind::Local(source),
            ty: Self::local_ty(body, source),
            span,
        });
        let iter = self.collection_iterator(op, collection, span, body);
        let item = body.push_local(LocalDecl {
            name: Some(item_name),
            ty: item_ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(item));
        let loop_body = body.push_block(body_span);
        fill(self, item, body, loop_body)?;
        body.push_stmt_to_block(
            block,
            Stmt::For {
                pat,
                iter,
                body: loop_body,
                walk: smelt_hir::ListWalk::Iterator,
            },
        );
        Ok(())
    }

    /// The key type (`None` for a `Set`) and the value type of a collection
    /// whose `forEach` walks its entries live; `None` for any other receiver.
    fn walked_entry_types(
        &self,
        collection_ty: smelt_hir::TypeId,
    ) -> Option<(Option<smelt_hir::TypeId>, smelt_hir::TypeId)> {
        match self.ctx.krate.types.get(collection_ty) {
            Some(Type::Set(member)) => Some((None, *member)),
            Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) => {
                Some((Some(*key_ty), *value_ty))
            }
            _ => None,
        }
    }

    /// `collection.forEach(callback)` over a `Set`, a `Map` or a record where
    /// the callback is a value (`m.forEach(report)`) or the call is an
    /// expression: the loop of [`Self::collection_for_each`], calling the
    /// callback with the value, the key and the collection, as many of them as
    /// it takes. `None` when `collection` is no such collection.
    pub(in crate::lowering) fn collection_for_each_call(
        &mut self,
        callback_argument: &Argument<'_>,
        collection: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let collection_ty = Self::expr_ty(body, collection);
        let Some((map_key_ty, value_ty)) = self.walked_entry_types(collection_ty) else {
            return Ok(None);
        };
        let set = map_key_ty.is_none();
        let key_ty = map_key_ty.unwrap_or(value_ty);
        let undefined_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let param_tys = [value_ty, key_ty, collection_ty];
        self.type_rest_from_fixed_arguments(callback_argument, &param_tys);
        // The receiver is evaluated before the argument, with whatever lowering
        // the argument has to run first.
        let outer = body.push_block(span);
        let source = self.evaluated_once("__smelt_collection", collection, span, body, outer);
        let callback = self.with_stmt_block(outer, |this| {
            this.callback_argument_with_return_hint(
                callback_argument,
                &param_tys,
                undefined_ty,
                "collection forEach callback",
                body,
            )
        })?;
        let (callback, function) =
            self.callback_function(callback.expr, &param_tys, undefined_ty, span, body);
        let callback_ty = Self::expr_ty(body, callback);
        let callback_local =
            self.evaluated_once("__for_each_callback", callback, span, body, outer);
        let keyed = !set && (function.params.len() >= 2 || function.rest.is_some());
        let (op, item_ty) = if keyed {
            let entry_ty = self
                .ctx
                .krate
                .types
                .intern(Type::Tuple(vec![key_ty, value_ty]));
            (DictProjectionOp::Entries, entry_ty)
        } else {
            (DictProjectionOp::Values, value_ty)
        };
        let walk = ForEachWalk {
            source,
            op,
            item_name: self.ctx.krate.symbols.intern("__for_each_entry"),
            item_ty,
            span,
            body_span: span,
        };
        self.for_each_walk(&walk, body, outer, |this, item_local, arena, inner| {
            let mut read =
                |kind: ExprKind, ty: smelt_hir::TypeId| arena.push_expr(Expr { kind, ty, span });
            let mut part = |index: usize, ty: smelt_hir::TypeId| {
                let whole = read(ExprKind::Local(item_local), item_ty);
                if keyed {
                    read(
                        ExprKind::TupleIndex {
                            tuple: whole,
                            index,
                        },
                        ty,
                    )
                } else {
                    whole
                }
            };
            let value = part(1, value_ty);
            let key = part(0, key_ty);
            let whole = read(ExprKind::Local(source), collection_ty);
            let fixed = function.rest.unwrap_or(function.params.len());
            let mut given = vec![value, key, whole];
            let extra = given.split_off(fixed.min(given.len()));
            if let Some(list_ty) = function
                .rest
                .and_then(|index| function.params.get(index).copied())
                && let Some(Type::List(rest_item_ty)) = this.ctx.krate.types.get(list_ty).cloned()
            {
                let items = extra
                    .into_iter()
                    .map(|argument| read(ExprKind::TypeAssert { value: argument }, rest_item_ty))
                    .collect();
                given.push(read(ExprKind::ListLit(items), list_ty));
            }
            let callee = read(ExprKind::Local(callback_local), callback_ty);
            let outcome = read(
                ExprKind::ClosureCall {
                    callee,
                    args: given,
                },
                function.return_ty,
            );
            arena.push_stmt_to_block(inner, Stmt::Expr(outcome));
            Ok(())
        })?;
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Block(outer),
            ty: undefined_ty,
            span,
        })))
    }

    /// `callback` as the function it is called as, with its signature. A value of
    /// another static type (`any`, a union of functions, an optional one) is
    /// asserted to be a function of the parameters the method passes, which is
    /// what calling it asserts.
    fn callback_function(
        &mut self,
        callback: smelt_hir::ExprId,
        param_tys: &[smelt_hir::TypeId],
        return_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> (smelt_hir::ExprId, smelt_hir::FunctionType) {
        let (present, known) = self.present_function_value(callback, span, body);
        if let Some(function) = known {
            return (present, function);
        }
        let function = smelt_hir::FunctionType {
            may_throw: true,
            ..smelt_hir::FunctionType::new(param_tys.to_vec(), return_ty)
        };
        let ty = self
            .ctx
            .krate
            .types
            .intern(Type::Function(function.clone()));
        let asserted = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: present },
            ty,
            span,
        });
        (asserted, function)
    }

    /// Lower `collection.forEach((value, key, collection) => { ... })` over a
    /// `Set`, a `Map` or a record as the live walk `for...of` over it is:
    /// JavaScript visits an entry the callback adds and not one it deletes.
    ///
    /// The loop reads only what the callback names: the values when it takes one
    /// parameter, the entries when it takes the key as well. A `Set` hands its
    /// member as both, so its entry is the type of a member with no key type.
    fn collection_for_each(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        collection: smelt_hir::ExprId,
        (map_key_ty, value_ty): (Option<smelt_hir::TypeId>, smelt_hir::TypeId),
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(call.span.start, call.span.end);
        let collection_ty = Self::expr_ty(body, collection);
        let set = map_key_ty.is_none();
        let key_ty = map_key_ty.unwrap_or(value_ty);
        let keyed = !set && arrow.params.items.len() >= 2;
        let (op, item_ty) = if keyed {
            let entry_ty = self
                .ctx
                .krate
                .types
                .intern(Type::Tuple(vec![key_ty, value_ty]));
            (DictProjectionOp::Entries, entry_ty)
        } else {
            (DictProjectionOp::Values, value_ty)
        };
        let source = self.evaluated_once("__smelt_collection", collection, span, body, block);
        // A callback that takes the item alone names it: the loop's local is
        // that parameter.
        let named_item = match arrow.params.items.as_slice() {
            [only] => match &only.pattern {
                BindingPattern::BindingIdentifier(binding) => Some(binding),
                _ => None,
            },
            _ => None,
        };
        let item_name = if let Some(binding) = named_item {
            self.intern_source_name(binding.name.as_str())
        } else {
            self.ctx.krate.symbols.intern("__for_each_entry")
        };
        let walk = ForEachWalk {
            source,
            op,
            item_name,
            item_ty,
            span,
            body_span: self.arrow_body_span(arrow),
        };
        let mut param_names = Vec::new();
        for param in arrow.params.items.iter().take(3) {
            Self::binding_pattern_names(&param.pattern, &mut param_names);
        }
        let saved_locals = param_names
            .iter()
            .map(|name| (name.clone(), self.scope.lookup(name)))
            .collect::<Vec<_>>();
        self.for_each_walk(&walk, body, block, |this, item_local, arena, inner| {
            if let Some(binding) = named_item {
                this.scope.bind(binding.name.to_string(), item_local);
                return this.for_each_callback_body(arrow, arena, inner);
            }
            for (position, param) in arrow.params.items.iter().take(3).enumerate() {
                let (value, ty) = if position == 2 {
                    let read = arena.push_expr(Expr {
                        kind: ExprKind::Local(source),
                        ty: collection_ty,
                        span,
                    });
                    (read, collection_ty)
                } else {
                    let read = arena.push_expr(Expr {
                        kind: ExprKind::Local(item_local),
                        ty: item_ty,
                        span,
                    });
                    if keyed {
                        // Entries are `[key, value]`; the callback takes the
                        // value first.
                        let (index, ty) = if position == 0 {
                            (1_usize, value_ty)
                        } else {
                            (0_usize, key_ty)
                        };
                        let part = arena.push_expr(Expr {
                            kind: ExprKind::TupleIndex { tuple: read, index },
                            ty,
                            span,
                        });
                        (part, ty)
                    } else {
                        (read, item_ty)
                    }
                };
                this.binding_declaration(
                    &param.pattern,
                    Some(value),
                    Some(ty),
                    false,
                    arena,
                    inner,
                )?;
            }
            this.for_each_callback_body(arrow, arena, inner)
        })?;
        for (name, prior) in saved_locals {
            if let Some(local) = prior {
                self.scope.bind(name, local);
            } else {
                self.scope.unbind(name.as_str());
            }
        }
        Ok(())
    }

    /// The `Map` or `Set` `collection` as the callback declares what it is handed: a
    /// parameter annotated `unknown` or `any` takes an entry whatever it holds, also
    /// one stored through a wider view that the collection's own type does not have.
    fn collection_at_callback_types(
        &mut self,
        collection: smelt_hir::ExprId,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let mut untyped = [None, None];
        for (declared, param) in untyped.iter_mut().zip(&arrow.params.items) {
            if let Some(annotation) = &param.type_annotation {
                let ty = self.ts_type_to_hir(&annotation.type_annotation)?;
                *declared = (self.ctx.krate.types.get(ty) == Some(&Type::Unknown)).then_some(ty);
            }
        }
        let [value, key] = untyped;
        let own = Self::expr_ty(body, collection);
        let seen = match self.ctx.krate.types.get(own) {
            Some(Type::Set(member)) => Type::Set(value.or(key).unwrap_or(*member)),
            Some(Type::JsMap(own_key, held)) => {
                Type::JsMap(key.unwrap_or(*own_key), value.unwrap_or(*held))
            }
            _ => return Ok(collection),
        };
        let ty = self.ctx.krate.types.intern(seen);
        if ty == own {
            return Ok(collection);
        }
        let span = self.span(arrow.span.start, arrow.span.end);
        Ok(body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: collection },
            ty,
            span,
        }))
    }

    /// Lower side-effecting `array.forEach((item) => { ... })` as a normal loop.
    pub(in crate::lowering) fn for_each_statement(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(false);
        };
        if member.property.name != "forEach" {
            return Ok(false);
        }
        let [Argument::ArrowFunctionExpression(arrow)] = call.arguments.as_slice() else {
            return Ok(false);
        };
        let Some(item_param) = arrow.params.items.first() else {
            // A `forEach` whose callback has no fixed item parameter — a bare
            // `() => ...` side effect or a rest-only `(...args) => ...` collector
            // — is not modeled by this statement-loop shortcut. Decline so the
            // general callback lowering (which supports rest parameters through
            // the closure-body path) handles it instead of failing here.
            return Ok(false);
        };
        // A parameter default and a rest parameter after the item only the
        // closure-body path applies.
        if arrow.params.rest.is_some()
            || arrow
                .params
                .items
                .iter()
                .any(|param| param.initializer.is_some())
        {
            return Ok(false);
        }
        // A receiver whose own type declares `forEach` is a user method call.
        let method = self.intern_source_name("forEach");
        if self.receiver_statically_declares_method(&member.object, "forEach", body) {
            return Ok(false);
        }
        let mut iter = self.expression(&member.object, body)?;
        let iter_ty = Self::expr_ty(body, iter);
        // An untyped value has the `forEach` of whatever it holds: the method
        // call asks it.
        let present_ty = self.optional_receiver_inner_type(iter_ty);
        if self.ctx.krate.types.get(present_ty) == Some(&Type::Unknown)
            || self.receiver_declares_method(present_ty, method)
        {
            return Ok(false);
        }
        let collection = self.collection_at_callback_types(iter, arrow, body)?;
        if let Some(entry) = self.walked_entry_types(Self::expr_ty(body, collection)) {
            self.collection_for_each(call, arrow, collection, entry, body, block)?;
            return Ok(true);
        }
        // `FormData` is the one keyed collection with no position to read at:
        // its callback walks the `[key, value]` entries its own `entries()`
        // answers, and takes the KEY second, not a numeric index.
        if self.is_modeled_class(iter_ty, smelt_stdlib::StdlibClass::FormData)
            && arrow.params.items.len() >= 2
        {
            let key_ty = self.ctx.krate.types.intern(Type::String);
            let value_ty = self.form_data_value_type();
            let span = self.span(call.span.start, call.span.end);
            let entry_ty = self
                .ctx
                .krate
                .types
                .intern(Type::Tuple(vec![key_ty, value_ty]));
            let entries_ty = self.ctx.krate.types.intern(Type::List(entry_ty));
            // The receiver is bound to a local ONLY when the callback declares
            // the spec's third parameter (the collection itself): the binding
            // exists so that parameter can be forwarded without evaluating the
            // receiver expression twice — `getForm().forEach(..)` must call
            // `getForm` once — and a callback that does not name it should not
            // pay for a local nobody reads (an erased map's extra binding is
            // two more `SmeltUnknown` mentions in the generated crate, which
            // is a ratchet regression for a value that did not change).
            let source_local = if arrow.params.items.len() >= 3 {
                Some(self.evaluated_once("__for_each_source", iter, span, body, block))
            } else {
                None
            };
            let projected = source_local.map_or(iter, |local| {
                body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty: iter_ty,
                    span,
                })
            });
            let entries = body.push_expr(Expr {
                kind: ExprKind::FormDataOp {
                    op: smelt_hir::FormDataOp::Entries,
                    form: projected,
                    args: Vec::new(),
                },
                ty: entries_ty,
                span,
            });
            let entry_symbol = self.ctx.krate.symbols.intern("__for_each_entry");
            let entry_local = body.push_local(LocalDecl {
                name: Some(entry_symbol),
                ty: entry_ty,
                mutable: false,
                span,
            });
            let entry_pat = body.push_pattern(Pattern::Binding(entry_local));
            let loop_body = body.push_block(self.arrow_body_span(arrow));
            let mut param_names = Vec::new();
            for param in arrow.params.items.iter().take(3) {
                Self::binding_pattern_names(&param.pattern, &mut param_names);
            }
            let saved_locals = param_names
                .iter()
                .map(|name| (name.clone(), self.scope.lookup(name)))
                .collect::<Vec<_>>();
            for (param_index, param) in arrow.params.items.iter().take(3).enumerate() {
                // Callback order is `(value, key, collection)`; entries are
                // `[key, value]`. The third parameter is the collection, which
                // JavaScript passes to every `forEach` callback and which was
                // simply left unbound before — a callback that declared it
                // reported an unresolved identifier for its own parameter.
                if param_index == 2 {
                    let Some(local) = source_local else {
                        continue;
                    };
                    let source_read = body.push_expr(Expr {
                        kind: ExprKind::Local(local),
                        ty: iter_ty,
                        span,
                    });
                    self.binding_declaration(
                        &param.pattern,
                        Some(source_read),
                        Some(iter_ty),
                        false,
                        body,
                        loop_body,
                    )?;
                    continue;
                }
                let (tuple_index, ty) = if param_index == 0 {
                    (1_usize, value_ty)
                } else {
                    (0_usize, key_ty)
                };
                let entry_read = body.push_expr(Expr {
                    kind: ExprKind::Local(entry_local),
                    ty: entry_ty,
                    span,
                });
                let extracted = body.push_expr(Expr {
                    kind: ExprKind::TupleIndex {
                        tuple: entry_read,
                        index: tuple_index,
                    },
                    ty,
                    span,
                });
                self.binding_declaration(
                    &param.pattern,
                    Some(extracted),
                    Some(ty),
                    false,
                    body,
                    loop_body,
                )?;
            }
            self.for_each_callback_body(arrow, body, loop_body)?;
            for (name, prior) in saved_locals {
                match prior {
                    Some(local) => {
                        self.scope.bind(name, local);
                    }
                    None => {
                        self.scope.unbind(name.as_str());
                    }
                }
            }
            body.push_stmt_to_block(
                block,
                Stmt::For {
                    pat: entry_pat,
                    iter: entries,
                    body: loop_body,
                    walk: smelt_hir::ListWalk::Method,
                },
            );
            return Ok(true);
        }
        let item_ty = match self.ctx.krate.types.get(iter_ty).cloned() {
            Some(Type::List(item_ty)) => item_ty,
            // A modeled host collection with one callback parameter iterates
            // its VALUES, the same answer the record arm below gives. Placed
            // before it because a host collection is a `Type::Class`, which no
            // structural arm matches.
            Some(Type::Class { .. })
                if self.is_modeled_class(iter_ty, smelt_stdlib::StdlibClass::FormData) =>
            {
                let value_ty = self.form_data_value_type();
                let list_ty = self.ctx.krate.types.intern(Type::List(value_ty));
                iter = body.push_expr(Expr {
                    kind: ExprKind::FormDataOp {
                        op: smelt_hir::FormDataOp::Values,
                        form: iter,
                        args: Vec::new(),
                    },
                    ty: list_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
                value_ty
            }
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Class { .. }) => {
                // An already-erased receiver was recorded where it was decided.
                let item_ty = if self.ctx.krate.types.get(iter_ty) == Some(&Type::Unknown) {
                    self.unknown_type(NotNewErasure::ErasedUpstream)
                } else {
                    self.erase(ErasureReason::ByName)
                };
                let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                iter = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: iter },
                    ty: list_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
                item_ty
            }
            Some(Type::Union(items))
                if items.iter().any(|item| {
                    matches!(
                        self.ctx.krate.types.get(*item),
                        Some(
                            Type::List(_)
                                | Type::Unknown
                                | Type::TypeParam { .. }
                                | Type::Mapped(_)
                                | Type::Class { .. }
                        )
                    )
                }) =>
            {
                let item_ty = self.erase(ErasureReason::ByName);
                let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                iter = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: iter },
                    ty: list_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                });
                item_ty
            }
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(member.object.span().start, member.object.span().end),
                    "array forEach statement receiver must be an array",
                ));
            }
        };
        // The third parameter is the list itself, which the loop then evaluates
        // once for both.
        let whole = arrow.params.items.get(2).map(|param| {
            let span = self.span(member.object.span().start, member.object.span().end);
            let list_ty = Self::expr_ty(body, iter);
            let source = self.evaluated_once("__for_each_source", iter, span, body, block);
            let mut read = || {
                body.push_expr(Expr {
                    kind: ExprKind::Local(source),
                    ty: list_ty,
                    span,
                })
            };
            iter = read();
            (param, read(), list_ty)
        });
        let item_binding = match &item_param.pattern {
            BindingPattern::BindingIdentifier(binding) => Some(binding),
            _ => None,
        };
        let item_symbol = if let Some(binding) = item_binding {
            self.intern_source_name(binding.name.as_str())
        } else {
            self.ctx.krate.symbols.intern("__for_each_item")
        };
        let item_local = body.push_local(LocalDecl {
            name: Some(item_symbol),
            ty: item_ty,
            mutable: false,
            span: self.span(item_param.span.start, item_param.span.end),
        });
        let saved_item_local =
            item_binding.map(|binding| self.scope.bind(binding.name.to_string(), item_local));
        let item_pat = body.push_pattern(Pattern::Binding(item_local));
        let index_binding = arrow
            .params
            .items
            .get(1)
            .map(|index_param| {
                let BindingPattern::BindingIdentifier(index_binding) = &index_param.pattern else {
                    return Err(SmeltError::unsupported(
                        self.span(index_param.span.start, index_param.span.end),
                        "array forEach statement index parameters must be identifiers",
                    ));
                };
                Ok(index_binding)
            })
            .transpose()?;
        let index_ty = self.ctx.krate.types.intern(Type::Float);
        let index_counter = index_binding.is_some().then(|| {
            let counter_symbol = self.ctx.krate.symbols.intern("__for_each_index");
            let counter_local = body.push_local(LocalDecl {
                name: Some(counter_symbol),
                ty: index_ty,
                mutable: true,
                span: self.span(call.span.start, call.span.end),
            });
            let zero = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Float(0.0)),
                ty: index_ty,
                span: self.span(call.span.start, call.span.end),
            });
            let counter_pat = body.push_pattern(Pattern::Binding(counter_local));
            body.push_stmt_to_block(
                block,
                Stmt::Let {
                    pat: counter_pat,
                    ty: index_ty,
                    value: Some(zero),
                },
            );
            counter_local
        });
        let loop_body = body.push_block(self.arrow_body_span(arrow));
        if item_binding.is_none() {
            let item_value = body.push_expr(Expr {
                kind: ExprKind::Local(item_local),
                ty: item_ty,
                span: self.span(item_param.span.start, item_param.span.end),
            });
            self.binding_declaration(
                &item_param.pattern,
                Some(item_value),
                Some(item_ty),
                false,
                body,
                loop_body,
            )?;
        }
        let saved_index_local =
            if let (Some(index_binding), Some(counter)) = (index_binding, index_counter) {
                let index_symbol = self.intern_source_name(index_binding.name.as_str());
                let index_local = body.push_local(LocalDecl {
                    name: Some(index_symbol),
                    ty: index_ty,
                    mutable: false,
                    span: self.span(index_binding.span.start, index_binding.span.end),
                });
                let counter_value = body.push_expr(Expr {
                    kind: ExprKind::Local(counter),
                    ty: index_ty,
                    span: self.span(index_binding.span.start, index_binding.span.end),
                });
                let index_pat = body.push_pattern(Pattern::Binding(index_local));
                body.push_stmt_to_block(
                    loop_body,
                    Stmt::Let {
                        pat: index_pat,
                        ty: index_ty,
                        value: Some(counter_value),
                    },
                );
                let one = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Float(1.0)),
                    ty: index_ty,
                    span: self.span(index_binding.span.start, index_binding.span.end),
                });
                let next = body.push_expr(Expr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Add,
                        lhs: counter_value,
                        rhs: one,
                    },
                    ty: index_ty,
                    span: self.span(index_binding.span.start, index_binding.span.end),
                });
                let target = body.push_expr(Expr {
                    kind: ExprKind::Local(counter),
                    ty: index_ty,
                    span: self.span(index_binding.span.start, index_binding.span.end),
                });
                body.push_stmt_to_block(
                    loop_body,
                    Stmt::Assign {
                        target,
                        value: next,
                    },
                );
                self.scope.bind(index_binding.name.to_string(), index_local)
            } else {
                None
            };
        let mut whole_names = Vec::new();
        if let Some((param, ..)) = whole {
            Self::binding_pattern_names(&param.pattern, &mut whole_names);
        }
        let saved_whole = whole_names
            .into_iter()
            .map(|name| {
                let prior = self.scope.lookup(&name);
                (name, prior)
            })
            .collect::<Vec<_>>();
        if let Some((param, list, list_ty)) = whole {
            self.binding_declaration(
                &param.pattern,
                Some(list),
                Some(list_ty),
                false,
                body,
                loop_body,
            )?;
        }
        self.for_each_callback_body(arrow, body, loop_body)?;
        for (name, prior) in saved_whole {
            if let Some(local) = prior {
                self.scope.bind(name, local);
            } else {
                self.scope.unbind(name.as_str());
            }
        }
        if let Some(index_binding) = index_binding {
            if let Some(prior) = saved_index_local {
                self.scope.bind(index_binding.name.to_string(), prior);
            } else {
                self.scope.unbind(index_binding.name.as_str());
            }
        }
        if let Some(item_binding) = item_binding {
            if let Some(Some(prior)) = saved_item_local {
                self.scope.bind(item_binding.name.to_string(), prior);
            } else {
                self.scope.unbind(item_binding.name.as_str());
            }
        }
        body.push_stmt_to_block(
            block,
            Stmt::For {
                pat: item_pat,
                iter,
                body: loop_body,
                walk: smelt_hir::ListWalk::Method,
            },
        );
        Ok(true)
    }

    /// Lower a `forEach` callback body, whichever form the arrow uses.
    ///
    /// Since oxc 0.147 a concise arrow (`value => total += value`) carries its
    /// body as an expression rather than a block holding one
    /// `ExpressionStatement`, so iterating block statements alone silently
    /// dropped the whole body.
    pub(in crate::lowering) fn for_each_callback_body(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if let Some(body_expression) = arrow.get_expression() {
            return self.for_each_callback_expression(body_expression, body, block);
        }
        for statement in arrow_block_statements(arrow) {
            self.for_each_callback_statement(statement, body, block)?;
        }
        Ok(())
    }

    /// Lower one expression appearing in `forEach` callback statement position.
    ///
    /// An assignment needs the callback-specific treatment (global writes,
    /// negative-index and length writes, array destructuring, and the
    /// captured-const rejection); anything else lowers as a plain expression
    /// statement.
    pub(in crate::lowering) fn for_each_callback_expression(
        &mut self,
        expression: &Expression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let Expression::AssignmentExpression(assign) = expression else {
            let value = self.expression(expression, body)?;
            body.push_stmt_to_block(block, Stmt::Expr(value));
            return Ok(());
        };
        if let Some(set) = self.try_global_assignment_expression(assign, body)? {
            body.push_stmt_to_block(block, Stmt::Expr(set));
            return Ok(());
        }
        if self.try_lower_negative_bracket_write_statement(assign, body, block)? {
            return Ok(());
        }
        if self.destructuring_assignment_statement(assign, body, block)? {
            return Ok(());
        }
        let (target, value) = self.assignment_parts(assign, body)?;
        if let Some(local_decl) = body.expr_at(target).and_then(|expr| match expr.kind {
            ExprKind::Local(local) => body.local_at(local),
            _ => None,
        }) && !local_decl.mutable
        {
            return Err(SmeltError::unsupported(
                self.span(assign.span.start, assign.span.end),
                "callback assignment to captured const local is not supported",
            ));
        }
        let store = self.store_statement(target, value, body);
        body.push_stmt_to_block(block, store);
        Ok(())
    }

    /// Lower one statement of a callback body into `block`.
    ///
    /// The active statement block is swapped for `block` around the lowering
    /// and restored afterwards, so nested callbacks each append to their own
    /// block rather than to whichever one was current when lowering started.
    pub(in crate::lowering) fn for_each_callback_statement(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        self.with_stmt_block(block, |this| {
            this.for_each_callback_statement_in_sink(statement, body, block)
        })
    }

    /// [`Self::for_each_callback_statement`] with the statement sink already
    /// pointing at `block`.
    fn for_each_callback_statement_in_sink(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        match statement {
            Statement::ExpressionStatement(expr_stmt) => {
                if matches!(&expr_stmt.expression, Expression::AssignmentExpression(_)) {
                    self.for_each_callback_expression(&expr_stmt.expression, body, block)
                } else {
                    self.statement_in_block(statement, body, block)
                }
            }
            Statement::ReturnStatement(_) => {
                body.push_stmt_to_block(block, Stmt::Continue);
                Ok(())
            }
            Statement::BlockStatement(block_stmt) => {
                for child in &block_stmt.body {
                    self.for_each_callback_statement(child, body, block)?;
                }
                Ok(())
            }
            Statement::IfStatement(if_stmt) => {
                // As a statement `if` does: the test is a truthiness condition,
                // each branch sees the test's guard facts, and a branch's own
                // facts (an assignment in it) stay in that branch. Without the
                // scopes, `if (isNaN(d)) { result = NaN; return; }` narrowed
                // `result` for the statements after it, and the following
                // `result == null` folded to `false` (date-fns' `closestIndexTo`).
                let cond = self.condition_expression(&if_stmt.test, body)?;
                let then_narrowing = self.guard_narrowing(&if_stmt.test, body);
                let mut branches = vec![&if_stmt.consequent];
                branches.extend(&if_stmt.alternate);
                let mut join = self.open_join(&branches);
                let then_block = body.push_block(self.statement_span(&if_stmt.consequent));
                self.with_narrowing(Some(then_narrowing.unwrap_or_default()), |this| {
                    this.for_each_callback_statement(&if_stmt.consequent, body, then_block)?;
                    this.end_branch(&mut join, Some(&if_stmt.consequent), body);
                    Ok::<_, SmeltError>(())
                })?;
                let else_narrowing = self.inverse_guard_narrowing(&if_stmt.test, body);
                let alternate = if_stmt.alternate.as_ref();
                let else_block =
                    alternate.map(|branch| body.push_block(self.statement_span(branch)));
                self.with_narrowing(Some(else_narrowing.unwrap_or_default()), |this| {
                    if let (Some(branch), Some(else_block)) = (alternate, else_block) {
                        this.for_each_callback_statement(branch, body, else_block)?;
                    }
                    this.end_branch(&mut join, alternate, body);
                    Ok::<_, SmeltError>(())
                })?;
                self.close_join(join, body);
                body.push_stmt_to_block(
                    block,
                    Stmt::If {
                        cond,
                        then_block,
                        else_block,
                    },
                );
                Ok(())
            }
            _ => self.statement_in_block(statement, body, block),
        }
    }
}
