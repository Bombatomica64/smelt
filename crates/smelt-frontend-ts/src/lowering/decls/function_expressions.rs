//! Function expressions lowered to items: the item for a `function () {}`
//! value, its free names and captures, and self-recursive function expressions
//! lifted to a reserved slot.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::checker_types::iterator_shape::returned_expression_spans;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::param_prelude::BoundParam;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use oxc::ast::ast::BindingPattern;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, Function, FunctionOwner, FunctionType, Item, LocalDecl,
    Param, Pattern, Stmt, Type,
};
use std::collections::HashSet;

impl ModuleBuilder<'_> {
    /// The ABI type of a `function` expression's parameter and the default
    /// initializer its body prelude applies, if any.
    ///
    /// Rule: a function expression's parameter list means what the same list
    /// means on a function declaration. Without a contextual parameter at
    /// `index`, the parameter takes the declaration ABI
    /// ([`Self::function_parameter_abi`]): `x?: T` is `T | undefined`, and a
    /// defaulted `x = d` (annotated or typed from `d`) is `T | undefined` for
    /// callers, with `d` applied in the callee when the argument is
    /// `undefined`, so `f()`, `f(1)` and a call through a stored handle all
    /// see the default. A contextual parameter (`const f: (c?: number) =>
    /// number = function (c = 1) {..}`) keeps the slot's own type, or the
    /// annotation as written (the call site adapts it to the slot, as for
    /// `function (target?: unknown)` at `(target?: V) => ..`); its default
    /// runs whenever that type admits `undefined`
    /// (also a default equal to the type's zero value, which an `undefined`
    /// argument would otherwise lose). A slot that never passes `undefined`
    /// (`const f: (c: number) => number = function (c = 1) {..}`) never runs
    /// it. Behavior: every omitted or `undefined` argument reads the default, a passed value (`null` included) does not.
    /// Types: the parameter is the annotated or default-inferred type, never
    /// erased when the source spells or initializes it.
    ///
    /// `Ok(None)` is a parameter the source neither annotates nor initializes
    /// and no context types: the caller decides how to lower it.
    pub(in crate::lowering) fn function_expression_param_abi<'src>(
        &mut self,
        param: &'src oxc::ast::ast::FormalParameter<'src>,
        contextual: Option<smelt_hir::TypeId>,
    ) -> Result<
        Option<(
            smelt_hir::TypeId,
            Option<&'src oxc::ast::ast::Expression<'src>>,
        )>,
        SmeltError,
    > {
        let Some(contextual) = contextual else {
            if param.type_annotation.is_none() && param.initializer.is_none() {
                return Ok(self.contextual_parameter_type(param).map(|ty| (ty, None)));
            }
            return self.function_parameter_abi(param).map(Some);
        };
        let ty = match &param.type_annotation {
            Some(annotation) => {
                let annotated = self.ts_type_to_hir(&annotation.type_annotation)?;
                let annotated = self.tuple_stored_as_context(annotated, contextual);
                let widened = self.presence_widened_param_type(param, annotated);
                // An erased parameter already holds `undefined`.
                if param.optional
                    && !matches!(self.ctx.krate.types.get(widened), Some(Type::Unknown))
                {
                    smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, widened)
                } else {
                    widened
                }
            }
            None if !self.slot_may_pass_undefined(contextual) => {
                return Ok(Some((contextual, None)));
            }
            None => contextual,
        };
        Ok(Some(self.defaulted_parameter_abi(param, ty)))
    }

    /// Whether a slot whose parameter has type `ty` can pass `undefined`.
    fn slot_may_pass_undefined(&self, ty: smelt_hir::TypeId) -> bool {
        let types = &self.ctx.krate.types;
        let (present, undefined, _) = smelt_hir::type_normalize::peel_optional(types, ty);
        let absent = |arm: smelt_hir::TypeId| matches!(types.get(arm), Some(Type::None(_)));
        undefined
            || self.holds_undefined(present)
            || absent(present)
            || matches!(types.get(present), Some(Type::TypeParam { .. }))
            || matches!(types.get(present), Some(Type::Union(arms)) if arms.iter().copied().any(absent))
    }

    /// Lower a synthetic object-table function while preserving exact key spelling.
    pub(in crate::lowering) fn function_expression_item_with_source_name(
        &mut self,
        name_text: &str,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.function_expression_item_with_receiver(name_text, function, type_hint, None)
    }

    /// Lift a function expression, optionally binding it as a class method.
    pub(in crate::lowering) fn function_expression_item_with_receiver(
        &mut self,
        name_text: &str,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        receiver: Option<(smelt_hir::Symbol, smelt_hir::TypeId)>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.function_expression_item_into_slot(name_text, function, type_hint, receiver, None)
    }

    /// Lift a function expression, writing it into an already-reserved item slot.
    ///
    /// `slot` is the reservation made *before* the body is lowered so that the
    /// body can already reference the item — the mechanism a self-recursive named
    /// function expression needs, and the same one `function_declaration` uses for
    /// hoisted local declarations (`LocalScope::function_item`). With `slot` as
    /// `None` this pushes a fresh item, which is the ordinary lift.
    pub(in crate::lowering) fn function_expression_item_into_slot(
        &mut self,
        name_text: &str,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        receiver: Option<(smelt_hir::Symbol, smelt_hir::TypeId)>,
        slot: Option<smelt_hir::ItemId>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let Some(function_body) = &function.body else {
            return Err(SmeltError::unsupported(
                self.span(function.span.start, function.span.end),
                "function expressions must have a body",
            ));
        };
        if function.params.rest.is_some() {
            return Err(SmeltError::unsupported(
                self.span(function.span.start, function.span.end),
                "object namespace method rest parameters are not lowered yet",
            ));
        }

        let name = self.intern_exact_source_name(name_text);
        let (type_params, hinted_function, mut return_ty, body, params, errors) = self.with_function_type_parameter_scope(function.type_parameters.as_deref(), crate::lowering::ty::element_params::FunctionSignature::of_function(function), |this, type_params| {
            let hinted_function =
                type_hint.and_then(|ty| match this.ctx.krate.types.get(ty).cloned() {
                    Some(Type::Function(function_ty)) => Some(function_ty),
                    _ => None,
                });
            let return_ty = if let Some(return_type) = &function.return_type {
                match this.function_return_annotation_type(function, &return_type.type_annotation) {
                    Ok(value) => value,
                    Err(error) => {
                        return Err(error);
                    }
                }
            } else if let Some(function_ty) = &hinted_function {
                function_ty.return_ty
            } else {
                this.function_return_type_or_overload(function, name_text)
                    .unwrap_or_else(|_| this.erase(ErasureReason::MissingAnnotation))
            };
            if function.r#async
                && !function.generator
                && !matches!(this.ctx.krate.types.get(return_ty), Some(Type::Future(_)))
            {
                return Err(SmeltError::unsupported(
                    this.span(function.span.start, function.span.end),
                    "async functions must declare a Promise<T> return type",
                ));
            }

            let mut ctx = this.nested_fn_ctx(BodyKind::Function, function.r#async, Some(return_ty));
            // A lifted specialization keeps its concrete `this` through `this as T`.
            ctx.preserve_receiver = receiver.is_some();
            let scope = ScopeGroups::BINDINGS.with(ScopeGroups::NARROWINGS);
            let (body, params, errors) = this.with_nested_body(ctx, scope, |this, _| {
                let mut body = Body::new(
                    None,
                    this.span(function_body.span.start, function_body.span.end),
                );
                body.set_generator(function.generator);
                let mut params = Vec::new();
                let mut errors = Vec::new();
                let mut bound_params = Vec::new();
                if let Some((_, receiver_ty)) = receiver {
                    let this_name = this.intern_source_name("this");
                    let this_local = body.push_local(LocalDecl {
                        name: Some(this_name),
                        ty: receiver_ty,
                        mutable: true,
                        span: this.span(function.span.start, function.span.start),
                    });
                    body.params.push(this_local);
                    this.scope.bind("this".to_owned(), this_local);
                    params.push(Param {
                        name: this_name,
                        local: this_local,
                        ty: receiver_ty,
                        span: this.span(function.span.start, function.span.start),
                    });
                }

                for (index, param) in function.params.items.iter().enumerate() {
                    let result = (|| {
                        let contextual = hinted_function
                            .as_ref()
                            .and_then(|hinted| this.contextual_param_type_at(hinted, index));
                        let Some((ty, default_initializer)) =
                            this.function_expression_param_abi(param, contextual)?
                        else {
                            return Err(SmeltError::unsupported(
                                this.span(param.span.start, param.span.end),
                                if hinted_function.is_some() {
                                    "function expression parameter is missing from contextual callable type"
                                } else {
                                    "function expression parameters must have explicit type annotations"
                                },
                            ));
                        };
                        let (param_name, param_span) = this.received_param_name(param, index);
                        let local = body.push_local(LocalDecl {
                            name: Some(param_name),
                            ty,
                            mutable: false,
                            span: param_span,
                        });
                        body.params.push(local);
                        if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                            this.scope.bind(binding.name.to_string(), local);
                        }
                        bound_params.extend(BoundParam::new(
                            param,
                            default_initializer,
                            (local, ty),
                            (param_name, param_span),
                        ));
                        params.push(Param {
                            name: param_name,
                            local,
                            ty,
                            span: param_span,
                        });
                        debug_assert_eq!(
                            usize::try_from(local.0).unwrap_or(usize::MAX),
                            index + usize::from(receiver.is_some()),
                            "function expression parameters should be added in source order",
                        );
                        Ok(())
                    })();
                    if let Err(error) = result {
                        errors.push(error);
                        break;
                    }
                }
                let receiver_count = usize::from(receiver.is_some());
                let source_param_count = params.len().saturating_sub(receiver_count);
                if errors.is_empty()
                    && let Some(function_ty) = &hinted_function
                    && function_ty.params.len() > source_param_count
                {
                    for (index, ty) in function_ty
                        .params
                        .iter()
                        .copied()
                        .enumerate()
                        .skip(source_param_count)
                    {
                        let param_name = this.intern_source_name(&format!("__unused{index}"));
                        let local = body.push_local(LocalDecl {
                            name: Some(param_name),
                            ty,
                            mutable: false,
                            span: this.span(function.span.start, function.span.end),
                        });
                        body.params.push(local);
                        params.push(Param {
                            name: param_name,
                            local,
                            ty,
                            span: this.span(function.span.start, function.span.end),
                        });
                    }
                }
                if let Err(error) = this.bind_parameters(bound_params, &mut body) {
                    errors.push(error);
                }
                let generator_yields = function
                    .generator
                    .then(|| this.initialize_generator_yield_accumulator(function, &mut body));
                this.fn_ctx.generator = generator_yields;
                if let Err(error) = this.predeclare_body(&function_body.statements, &mut body) {
                    errors.push(error);
                }
                for statement in crate::lowering::hoisting::hoisted_statements(&function_body.statements) {
                    if let Err(error) = this.statement(statement, &mut body) {
                        errors.push(error);
                    }
                }
                if let Some(accumulator) = generator_yields {
                    Self::push_generator_return(accumulator, function, &mut body);
                }
                if function.r#async {
                    body.finish_async();
                }

                (body, params, errors)
            });
            Ok((type_params, hinted_function, return_ty, body, params, errors))
        })?;
        if let Some(error) = errors.into_iter().next() {
            return Err(error);
        }

        if function.generator && function.return_type.is_none() && hinted_function.is_none() {
            return_ty = self.inferred_generator_type(&body, function.r#async, function);
        }
        if function.generator && (function.return_type.is_some() || hinted_function.is_some()) {
            return_ty = self.generator_type_with_fallthrough(&body, return_ty);
        }

        let body_id = self.ctx.krate.push_body(body);
        let lifted = Item::Function(Function {
            name,
            span: self.span(function.span.start, function.span.end),
            type_params,
            params,
            rest: None,
            required_params: None,
            length: Some(Self::formal_parameters_function_length(&function.params)),
            return_ty,
            is_async: function.r#async,
            is_test: false,
            body: Some(body_id),
            owner: receiver.map_or(FunctionOwner::Module, |(class, _)| {
                FunctionOwner::ClassMethod {
                    class,
                    method: name,
                }
            }),
        });
        // A reserved slot is overwritten in place so that references lowered
        // during the body above — a self-recursive call resolving through the
        // reservation — keep pointing at this item rather than at a second copy.
        if let Some(slot) = slot {
            let index = usize::try_from(slot.0).unwrap_or(usize::MAX);
            if let Some(existing) = self.ctx.krate.items.get_mut(index) {
                *existing = lifted;
                self.lifted_functions.insert(slot);
                return Ok(slot);
            }
        }
        let item = self.declare_class_member(lifted);
        self.lifted_functions.insert(item);
        Ok(item)
    }

    /// Collect the free (unbound-by-this-function) names referenced in a function
    /// expression's body.
    ///
    /// Purely an AST walk over `collect_statement_capture_names`, so it can run
    /// *before* the body is lowered — which is what the self-recursion decision
    /// needs. Parameter names (including the rest parameter) are excluded, so what
    /// comes back is exactly the set of names the body expects its surroundings to
    /// supply, plus the function's own name when it recurses.
    fn function_expression_free_names(
        &self,
        function: &oxc::ast::ast::Function<'_>,
    ) -> Vec<String> {
        let mut param_names = HashSet::new();
        for param in &function.params.items {
            if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                param_names.insert(binding.name.as_str().to_owned());
            }
        }
        if let Some(rest) = &function.params.rest
            && let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument
        {
            param_names.insert(binding.name.as_str().to_owned());
        }
        let mut free_names = Vec::new();
        if let Some(body) = &function.body {
            for statement in &body.statements {
                self.collect_statement_capture_names(statement, &param_names, &mut free_names);
            }
        }
        free_names.sort();
        free_names.dedup();
        free_names
    }

    /// Return whether a named function expression's body references its own name.
    ///
    /// `collect_statement_capture_names` reports only names that are ALREADY bound
    /// in the enclosing scope — it is a capture collector, not a free-variable
    /// collector — and a named function expression's own name is by definition not
    /// bound out there. So bind it to a probe for the duration of the scan and ask
    /// whether the walk reports it. That reuses the one visitor that already knows
    /// every expression and statement shape instead of adding a second one that
    /// would drift from it.
    pub(in crate::lowering) fn function_expression_is_self_recursive(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
    ) -> bool {
        let saved_bindings = self.scope.snapshot_bindings();
        self.scope
            .bind(name_text.to_owned(), smelt_hir::LocalId(u32::MAX));
        let free_names = self.function_expression_free_names(function);
        self.scope.restore_bindings(saved_bindings);
        free_names.iter().any(|name| name == name_text)
    }

    /// Return whether a function expression's body reads any binding that lives in
    /// the *enclosing* body rather than at module scope.
    ///
    /// The lift target is a module-owned item, which has no access to the
    /// surrounding body's locals, so a capturing self-recursive function expression
    /// cannot be lifted as-is and keeps the closure path. Its own name never counts
    /// as a capture — resolving that name is the point of the lift.
    pub(in crate::lowering) fn function_expression_captures_enclosing_scope(
        &self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
    ) -> bool {
        self.function_expression_free_names(function)
            .iter()
            .any(|name| name != name_text && self.scope.lookup(name.as_str()).is_some())
    }

    /// Lift a self-recursive named function expression to a module function item.
    ///
    /// The item slot is **reserved before the body is lowered** and the source name
    /// is bound to it for exactly the duration of that lowering, so the body's
    /// self-references resolve through the ordinary
    /// `items` -> `Item::Function` -> `item_function_closure_expression` path while
    /// the name stays invisible to the rest of the module — which is precisely
    /// JavaScript's scoping rule for a named function expression.
    ///
    /// The reservation carries the signature the real lowering will derive
    /// (annotation, else the contextual callable hint, else `unknown`), because a
    /// self-reference lowered against the reservation reads its parameter types.
    /// Getting that wrong would coerce the recursive call's arguments against a
    /// signature the finished item does not have.
    pub(in crate::lowering) fn lift_self_recursive_function_expression(
        &mut self,
        name_text: &str,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        span: oxc::span::Span,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let slot = self.reserve_self_recursive_function_slot(name_text, function, type_hint);
        let previous = self.items.insert(name_text.to_owned(), slot);
        let lifted = self.function_expression_item_into_slot(
            name_text,
            function,
            type_hint,
            None,
            Some(slot),
        );
        match previous {
            Some(item) => {
                self.items.insert(name_text.to_owned(), item);
            }
            None => {
                self.items.remove(name_text);
            }
        }
        let item = lifted?;
        self.item_function_closure_expression(item, span.start, span.end, outer_body)
    }

    /// Lower a function expression that names itself in its own body while
    /// reading the enclosing one: a block that binds the name to a local, whose
    /// value is the closure `lower` builds.
    ///
    /// The name is visible in the function's own body only, as JavaScript
    /// scopes it, so the enclosing binding of that name (if any) is back in
    /// place afterwards. The local exists before the body is lowered, for the
    /// body to capture; its type is what the signature says before the body is
    /// known. A closure that turns out to have another type (an inferred
    /// return, a throw) keeps it for the surrounding expression, and only the
    /// calls the body makes to itself go through the first one.
    pub(in crate::lowering) fn self_named_closure(
        &mut self,
        name_text: &str,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
        lower: impl FnOnce(&mut Self, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(function.span.start, function.span.end);
        let own_ty = self.own_name_type(function, type_hint);
        let own_ty = self.listing_params_in_scope(own_ty, function.type_parameters.as_deref());
        let symbol = self.intern_source_name(name_text);
        let block = body.push_block(span);
        let own = body.push_local(LocalDecl {
            name: Some(symbol),
            ty: own_ty,
            mutable: false,
            span,
        });
        let enclosing = self.scope.bind(name_text.to_owned(), own);
        let lowered = self.with_stmt_block(block, |this| lower(this, body));
        match enclosing {
            Some(local) => {
                self.scope.bind(name_text.to_owned(), local);
            }
            None => self.scope.unbind(name_text),
        }
        let closure = lowered?;
        let ty = Self::expr_ty(body, closure);
        let bind = |local, local_ty, value, arena: &mut Body| {
            let pat = arena.push_pattern(Pattern::Binding(local));
            arena.push_stmt_to_block(
                block,
                Stmt::Let {
                    pat,
                    ty: local_ty,
                    value: Some(value),
                },
            );
        };
        let held = if ty == own_ty {
            bind(own, own_ty, closure, body);
            own
        } else {
            let held = body.push_local(LocalDecl {
                name: None,
                ty,
                mutable: false,
                span,
            });
            bind(held, ty, closure, body);
            let value = body.push_expr(Expr {
                kind: ExprKind::Local(held),
                ty,
                span,
            });
            bind(own, own_ty, value, body);
            held
        };
        let tail = body.push_expr(Expr {
            kind: ExprKind::Local(held),
            ty,
            span,
        });
        if let Some(entry) = body.block_at_mut(block) {
            entry.tail = Some(tail);
        }
        Ok(body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        }))
    }

    /// The type a function expression's own name has inside its body: the
    /// contextual type, else its annotations, else what the checker infers.
    fn own_name_type(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> smelt_hir::TypeId {
        if let Some((ty, hinted)) = self.function_expression_hint(type_hint)
            && !function.generator
            && (!function.r#async
                || matches!(
                    self.ctx.krate.types.get(hinted.return_ty),
                    Some(Type::Future(_))
                ))
        {
            return ty;
        }
        // not a new erasure: the closure's own lowering decides and records
        // the type of an unannotated parameter or return.
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        let mut params = Vec::new();
        for param in &function.params.items {
            let ty = self
                .function_expression_param_abi(param, None)
                .ok()
                .flatten()
                .map_or(unknown, |(ty, _)| ty);
            params.push(ty);
        }
        let rest = function.params.rest.as_ref().map(|rest| {
            let ty = rest
                .type_annotation
                .as_ref()
                .and_then(|annotation| self.ts_type_to_hir(&annotation.type_annotation).ok())
                .unwrap_or(unknown);
            params.push(ty);
            params.len() - 1
        });
        let return_ty = match &function.return_type {
            Some(annotation) => self
                .body_answer_type(&annotation.type_annotation, || {
                    returned_expression_spans(function)
                })
                .ok(),
            None => self.checker_function_return_type(function.span.start, function.span.end),
        }
        .unwrap_or(unknown);
        self.ctx.krate.types.intern(Type::Function(FunctionType {
            rest,
            required_params: Some(Self::required_parameter_count(&function.params)),
            is_async: function.r#async,
            ..FunctionType::new(params, return_ty)
        }))
    }

    /// Reserve the item slot a self-recursive function expression will occupy.
    ///
    /// The reservation is body-less and is overwritten by
    /// `function_expression_item_into_slot`; only its *signature* is read, by
    /// self-references lowered inside the body. Parameter and return types are
    /// resolved by the same precedence the real lift uses, and a parameter that
    /// resolves to neither an annotation nor a hint gets `unknown` here — the real
    /// lift raises the named error for that shape, at which point this reservation
    /// is discarded along with the lift.
    pub(in crate::lowering) fn reserve_self_recursive_function_slot(
        &mut self,
        name_text: &str,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> smelt_hir::ItemId {
        let hinted = type_hint.and_then(|ty| match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::Function(function_ty)) => Some(function_ty),
            _ => None,
        });
        // not a new erasure: a provisional, body-less slot signature that the
        // real lift overwrites; the lift decides (and records) these types.
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        let span = self.span(function.span.start, function.span.end);
        let mut params = Vec::new();
        for (index, param) in function.params.items.iter().enumerate() {
            let ty = param
                .type_annotation
                .as_ref()
                .and_then(|annotation| self.ts_type_to_hir(&annotation.type_annotation).ok())
                .or_else(|| {
                    hinted
                        .as_ref()
                        .and_then(|hinted| self.contextual_param_type_at(hinted, index))
                })
                .unwrap_or(unknown);
            let name = match &param.pattern {
                BindingPattern::BindingIdentifier(binding) => {
                    self.intern_source_name(binding.name.as_str())
                }
                _ => self.intern_source_name(&format!("__unused{index}")),
            };
            params.push(Param {
                name,
                local: smelt_hir::LocalId(u32::try_from(index).unwrap_or(0)),
                ty,
                span,
            });
        }
        let return_ty = function
            .return_type
            .as_ref()
            .and_then(|annotation| {
                self.body_answer_type(&annotation.type_annotation, || {
                    returned_expression_spans(function)
                })
                .ok()
            })
            .or_else(|| hinted.as_ref().map(|function_ty| function_ty.return_ty))
            .unwrap_or(unknown);
        let name = self.intern_exact_source_name(name_text);
        self.declare_class_member(Item::Function(Function {
            name,
            span,
            type_params: Vec::new(),
            params,
            rest: None,
            required_params: None,
            length: Some(Self::formal_parameters_function_length(&function.params)),
            return_ty,
            is_async: function.r#async,
            is_test: false,
            body: None,
            owner: FunctionOwner::Module,
        }))
    }
}
