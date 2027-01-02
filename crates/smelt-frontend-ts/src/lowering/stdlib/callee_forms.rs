//! Calls decided by the syntactic form of the callee: a computed member, a
//! private member, `console`, a constructed value, the result of another call, an
//! asserted callee, or a name bound to a value rather than an item.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::decls::overload_bodies::LoweredBody;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::private_in::PrivateUse;
use crate::lowering::spread_arguments::CallArg;
use oxc::ast::ast::Expression;
use oxc::span::GetSpan;
use smelt_hir::{Body, ErasureReason, Expr, ExprKind, Span, Type};

impl ModuleBuilder<'_> {
    /// Call `object[key](..)` through the value the member read produces.
    pub(in crate::lowering) fn computed_member_value_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        member: &oxc::ast::ast::ComputedMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // An iterator's `[Symbol.iterator]()` answers the iterator itself:
        // that is what makes it iterable (`for (const k of map.keys())`).
        // A synchronous generator (a `function*` result, or a collection
        // iterator) is one, so the call is the receiver, with its type.
        if call.arguments.is_empty()
            && let Expression::StaticMemberExpression(key) = &member.expression
            && key.property.name == "iterator"
            && self
                .host_global(&key.object)
                .is_some_and(|host| host.name() == "Symbol")
        {
            let mark = self.speculation_mark(body);
            let receiver = self.expression(&member.object, body)?;
            if matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, receiver)),
                Some(Type::Generator {
                    is_async: false,
                    ..
                })
            ) {
                return Ok(receiver);
            }
            // An instance whose class declares `[Symbol.iterator]()` calls
            // it, typed as it is declared (a generator, an `Iterator<T>`).
            if let Some(call) = self.symbol_iterator_method_call(
                receiver,
                self.span(call.span.start, call.span.end),
                body,
            ) {
                return Ok(call);
            }
            // An array, a `Set`, a `Map` or a string answers its live iterator.
            if matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, receiver)),
                Some(Type::List(_) | Type::Set(_) | Type::JsMap(..) | Type::String)
            ) && let Some(iterator) =
                self.fresh_iterator(receiver, self.span(call.span.start, call.span.end), body)?
            {
                return Ok(iterator);
            }
            self.roll_back_to(mark, body);
        }
        self.computed_member_value_call_inner(call, member, body)
    }

    /// Call `object[key](..)` through the value the member read produces.
    fn computed_member_value_call_inner(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        member: &oxc::ast::ast::ComputedMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // JavaScript evaluates the callee (`object[key]`) before the
        // arguments, so the member read is lowered first.
        let callee = self.computed_member(member, body)?;
        self.member_value_call(callee, member.span, call, body)
    }

    /// Call `callee`, the value the member at `member_span` holds.
    pub(in crate::lowering) fn member_value_call(
        &mut self,
        callee: smelt_hir::ExprId,
        member_span: oxc::span::Span,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let callee_span = self.span(member_span.start, member_span.end);
        let callee = self.present_at_object_position(callee, callee_span, body);
        let mut callee = self.present_in_tested_chain(callee, call, body);
        let callee_ty = Self::expr_ty(body, callee);
        if self.callable_through_erased_abi(callee_ty) {
            return self.erased_value_call(callee, member_span, call, body);
        }
        if let Some(Type::Function(function)) = self.ctx.krate.types.get(callee_ty).cloned() {
            let fixed_param_count = function.rest.unwrap_or(function.params.len());
            if call.arguments.len() < fixed_param_count {
                // `fns[0](x)` may leave out trailing optional or defaulted
                // parameters: they receive `undefined`, as through any other
                // callee path. Omitting a required one is a `tsc` error.
                if call.arguments.len()
                    < self.closure_required_arg_count(&function, fixed_param_count)
                {
                    return Err(SmeltError::unsupported(
                        self.span(call.span.start, call.span.end),
                        "computed member call argument count does not match function",
                    ));
                }
                let args = self.typed_under_applied_closure_arguments(
                    &mut callee,
                    &function,
                    &call.arguments,
                    call.span,
                    body,
                )?;
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ClosureCall { callee, args },
                    ty: function.return_ty,
                    span: self.span(call.span.start, call.span.end),
                }));
            }
            let args = self.value_call_arguments(&mut callee, &function, call, body)?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall { callee, args },
                ty: function.return_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        // Any other callee type is not callable in TypeScript, so `tsc`
        // rejects the call before Smelt runs. Report it rather than
        // inventing a value: substituting the first argument (or
        // `undefined`) for the call's result silently drops the call.
        Err(SmeltError::unsupported(
            self.span(member_span.start, member_span.end),
            format!(
                "computed member callee is not callable ({:?})",
                self.ctx.krate.types.get(callee_ty)
            ),
        ))
    }

    /// `console.log`, `info` and `debug`, which print to standard output, and
    /// `console.warn` and `error`, which print to standard error.
    pub(in crate::lowering) fn console_output_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let stderr = matches!(member.property.name.as_str(), "warn" | "error");
        let span = self.span(call.span.start, call.span.end);
        if Self::call_has_spread_arguments(call) {
            return self.spread_console_call(stderr, call, body);
        }
        let mut args = Vec::new();
        for arg in &call.arguments {
            let value = self.argument(arg, body)?;
            let value = self.inspected_value(body, value);
            args.push((value, arg.span()));
        }
        self.formatted_console_call(stderr, args, span, body)
    }

    /// `process.stdout.write(text)` or `process.stderr.write(text)` of one
    /// string. `None` for any other call: bytes, an encoding or a callback go
    /// through the stream's value (`ExprKind::ProcessStream`).
    pub(in crate::lowering) fn process_stream_write_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let Expression::StaticMemberExpression(stream) = &member.object else {
            return Ok(None);
        };
        let Some(stderr) = self.process_stream_member(stream) else {
            return Ok(None);
        };
        let [argument] = call.arguments.as_slice() else {
            return Ok(None);
        };
        if member.property.name != "write"
            || !matches!(
                self.probe_argument_types(&call.arguments, body).first(),
                Some(Some(ty)) if matches!(self.ctx.krate.types.get(*ty), Some(Type::String))
            )
        {
            return Ok(None);
        }
        let text = self.argument(argument, body)?;
        let ty = self.ctx.krate.types.intern(Type::Bool);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::StreamWrite { text, stderr },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Call `receiver.#method(..)`.
    pub(in crate::lowering) fn private_member_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        member: &oxc::ast::ast::PrivateFieldExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // The member name carries the `#`, because a private name is its
        // own namespace: `this.#newResponse()` must not resolve to the
        // public `newResponse` field of the same class (Hono's `Context`
        // declares both, and resolving the private call to the public
        // arrow — whose body calls the private method — recurses forever).
        // See `intern_private_name`; a `#`-spelled name matches no builtin
        // or stdlib member either, which is exactly right.
        let private_name = format!("#{}", member.field.name.as_str());
        let read = (member.field.name.as_str(), PrivateUse::Read);
        if let Some(called) =
            self.on_private_class(&member.object, read, body, |this, tested| {
                this.private_member_call(call, member, tested).map(Some)
            })?
        {
            return Ok(called);
        }
        if let Some(expr) =
            self.class_static_method_call_named(call, &member.object, &private_name, body)?
        {
            return Ok(expr);
        }
        // A private static that holds a function: `C.#double(4)`.
        if let Some(callee) =
            self.static_member_read(&member.object, &private_name, member.span, body)?
        {
            let span = self.span(call.span.start, call.span.end);
            let callee = self.called_on_class(callee, &member.object, body, span)?;
            if let Some(expr) = self.callable_member_value_call(call, callee, body)? {
                return Ok(expr);
            }
        }
        if let Some(expr) = self.private_callable_field_call(call, member, body)? {
            return Ok(expr);
        }
        self.member_call(
            call,
            &member.object,
            &private_name,
            member.span,
            member.optional,
            body,
        )
    }

    /// Call the value of a `new` expression: `new Ctor(..)(..)`.
    pub(in crate::lowering) fn constructed_value_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_new: &oxc::ast::ast::NewExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // `new Ctor(...)(...)` — constructing a callable and invoking it
        // immediately (e.g. the lodash-compat `new Function(...)(...)`
        // template idiom). Lower the construction, then dispatch the call
        // through the constructed value's function type; spread arguments
        // beyond the callee's declared parameters are evaluated for their
        // effects only.
        let mut callee = self.new_expression_with_hint(callee_new, body, None)?;
        let callee_ty = Self::expr_ty(body, callee);
        let probed_arg_tys = self.probe_argument_types(&call.arguments, body);
        if let Some(function_ty) = self.function_member_type_for_args(
            callee_ty,
            Some(call.arguments.len()),
            &probed_arg_tys,
        ) && let Some(Type::Function(function)) = self.ctx.krate.types.get(function_ty).cloned()
        {
            let args = self.value_call_arguments(&mut callee, &function, call, body)?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall { callee, args },
                ty: function.return_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        if self.erased_or_union_surface(callee_ty) {
            let unknown_ty = self.erase_unless_unknown(callee_ty, ErasureReason::ByName);
            if Self::call_has_spread_arguments(call) {
                let args = self.packed_spread_call_arguments(unknown_ty, call, body)?;
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ClosureCallSpread { callee, args },
                    ty: unknown_ty,
                    span: self.span(call.span.start, call.span.end),
                }));
            }
            let args = call
                .arguments
                .iter()
                .map(|arg| self.argument(arg, body))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall { callee, args },
                ty: unknown_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        Err(SmeltError::unsupported(
            self.span(call.span.start, call.span.end),
            "constructed value is not callable",
        ))
    }

    /// Call a value with spread arguments: `(f ?? g)(...items)`.
    ///
    /// A `function` type takes them as its parameters declare; an erased callee
    /// takes the one list of everything passed.
    pub(super) fn spread_call_of_a_value(
        &mut self,
        mut callee: smelt_hir::ExprId,
        function: Option<&smelt_hir::FunctionType>,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.span.start, call.span.end);
        let (kind, ty) = if let Some(function) = function {
            let args = self.value_call_arguments(&mut callee, function, call, body)?;
            (ExprKind::ClosureCall { callee, args }, function.return_ty)
        } else {
            // not a new erasure: a callee value with no function type is already erased
            let ty = self.unknown_type(NotNewErasure::ErasedUpstream);
            let args = self.packed_spread_call_arguments(ty, call, body)?;
            (ExprKind::ClosureCallSpread { callee, args }, ty)
        };
        Ok(body.push_expr(Expr { kind, ty, span }))
    }

    /// Call the result of a call: `f(..)(..)`.
    pub(in crate::lowering) fn call_result_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let callee = match self.pinned_read(&call.callee, body) {
            Some(pinned) => pinned,
            None => self.call_expression(callee_call, body)?,
        };
        let callee_ty = Self::expr_ty(body, callee);
        // A rest parameter of a known element type takes the spread as any
        // function value's does, below.
        let fills_typed_rest = match self.ctx.krate.types.get(callee_ty) {
            Some(Type::Function(function)) => self
                .list_rest_param(function)
                .is_some_and(|rest| self.ctx.krate.types.get(rest.item_ty) != Some(&Type::Unknown)),
            _ => false,
        };
        // `f(x)(...args)`: the spread list is the argument list, not one argument.
        if Self::call_has_spread_arguments(call) && !fills_typed_rest {
            // not a new erasure: names the runtime call-ABI carrier type only.
            let unknown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
            self.ctx.krate.types.intern(Type::List(unknown_ty));
            let args = self.packed_spread_call_arguments(unknown_ty, call, body)?;
            let span = self.span(call.span.start, call.span.end);
            let fixed_return = match self.ctx.krate.types.get(callee_ty) {
                Some(Type::Function(function)) if function.rest.is_none() => {
                    Some(function.return_ty)
                }
                _ => None,
            };
            // A list cannot fill fixed parameters positionally at the Rust
            // level, so a fixed-arity callee is called through its erased view,
            // and its result narrows back to the declared return.
            let Some(return_ty) = fixed_return else {
                let ty = match self.ctx.krate.types.get(callee_ty) {
                    Some(Type::Function(function)) => function.return_ty,
                    _ => unknown_ty,
                };
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ClosureCallSpread { callee, args },
                    ty,
                    span,
                }));
            };
            let erased_callee = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: callee },
                ty: unknown_ty,
                span,
            });
            let result = body.push_expr(Expr {
                kind: ExprKind::ClosureCallSpread {
                    callee: erased_callee,
                    args,
                },
                ty: unknown_ty,
                span,
            });
            if self.ctx.krate.types.get(return_ty) == Some(&Type::Unknown) {
                return Ok(result);
            }
            return Ok(body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: result,
                    target: return_ty,
                },
                ty: return_ty,
                span,
            }));
        }
        let probed_arg_tys = self.probe_argument_types(&call.arguments, body);
        let Some(function_ty) = self.function_member_type_for_args(
            callee_ty,
            Some(call.arguments.len()),
            &probed_arg_tys,
        ) else {
            if self.ctx.krate.types.get(callee_ty) == Some(&Type::Unknown) {
                // `f(..)(..)` where the inner call's declared return type is
                // `any`/`unknown`. The value is still callable at runtime —
                // JavaScript looks the call up on the value, not on its
                // static type — so dispatch it through the erased callable
                // ABI, the same route the arity-shortfall branch below takes
                // for `negate(fn)()`. Lowering it to `undefined` instead
                // discarded the outer call *and* its arguments' effects, and
                // any assertion over the result then compared the wrong
                // value (`expect(makeAdder(2)(3)).toBe(5)` became a test that
                // `5` is not nullish).
                // not a new erasure: the inner call already returned `unknown`
                let unknown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
                let args = call
                    .arguments
                    .iter()
                    .map(|arg| self.argument(arg, body))
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ClosureCall { callee, args },
                    ty: unknown_ty,
                    span: self.span(call.span.start, call.span.end),
                }));
            }
            return Err(SmeltError::unsupported(
                self.span(callee_call.span.start, callee_call.span.end),
                "call expression callee must return a function",
            ));
        };
        let Some(Type::Function(function)) = self.ctx.krate.types.get(function_ty).cloned() else {
            return Err(SmeltError::unsupported(
                self.span(callee_call.span.start, callee_call.span.end),
                "call expression callee must return a function",
            ));
        };
        let mut callee = if callee_ty == function_ty {
            callee
        } else {
            self.callee_as_function(callee, function_ty, call, body)
        };
        // Optional and rest parameters relax the required arity:
        // `negate(fn)()` calls a `(...args: any[]) => boolean` value with
        // zero arguments, where the rest slot absorbs the empty tail.
        let mut required = function.required_params.unwrap_or(function.params.len());
        if let Some(rest_index) = function.rest {
            required = required.min(rest_index);
        }
        if call.arguments.len() < required {
            // The call omits at least one *required* parameter. `required`
            // already excludes the rest slot (it is clamped to `rest_index`
            // above), and a rest parameter only absorbs the surplus tail
            // *after* the required prefix — it can never satisfy a missing
            // required argument before the rest index. So a shortfall here is
            // a genuinely missing required argument regardless of whether a
            // rest slot exists. Such a call is rejected by `tsc` before Smelt
            // runs, but generic erased wrappers (`negate(fn)()`) still reach
            // here with unknown arity; dispatch those through the
            // arity-independent erased ABI rather than synthesizing a typed
            // `None` for a non-optional parameter.
            let unknown_ty = self.erase_with(ErasureReason::UnfilledGeneric, "arity shortfall");
            let callee = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: callee },
                ty: unknown_ty,
                span: self.span(callee_call.span.start, callee_call.span.end),
            });
            let args = call
                .arguments
                .iter()
                .map(|arg| self.argument(arg, body))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall { callee, args },
                ty: unknown_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        // Statically typed under-application: every omitted parameter is
        // optional or absorbed by the rest slot, so the call keeps its typed
        // ABI. Missing optional parameters become typed `None` values.
        let args = if fills_typed_rest && Self::call_has_spread_arguments(call) {
            self.value_call_arguments(&mut callee, &function, call, body)?
        } else {
            self.typed_under_applied_closure_arguments(
                &mut callee,
                &function,
                &call.arguments,
                call.span,
                body,
            )?
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: function.return_ty,
            span: self.span(call.span.start, call.span.end),
        }))
    }

    /// Lower a call's arguments for a call through a function value: spreads and
    /// surplus arguments fill the rest list, and without a rest parameter a
    /// spread fills the fixed parameters and the surplus goes.
    fn value_call_arguments(
        &mut self,
        callee: &mut smelt_hir::ExprId,
        function: &smelt_hir::FunctionType,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        let rest = self.list_rest_param(function);
        if rest.is_some() && Self::call_has_spread_arguments(call) {
            return self.spread_closure_call_arguments(
                function,
                rest,
                (&call.arguments, call.span),
                body,
            );
        }
        let expanded = self.expanded_call_arguments(&call.arguments, body)?;
        let span = self.span(call.span.start, call.span.end);
        let args = if rest.is_some() {
            let mut args = expanded
                .into_iter()
                .map(|argument| self.lower_call_arg(argument, None, body))
                .collect::<Result<Vec<_>, _>>()?;
            self.iterable_arguments_at_slots(&mut args, &function.params, function.rest, body)?;
            args
        } else {
            self.fixed_value_call_arguments(callee, function, expanded, span, body)?
        };
        self.pack_value_call_arguments(function, args, &[], span, body)
    }

    /// The arguments of a call through a function value without a rest
    /// parameter: a list spread fills the parameters it covers, and what no
    /// parameter takes is only evaluated.
    pub(super) fn fixed_value_call_arguments(
        &mut self,
        callee: &mut smelt_hir::ExprId,
        function: &smelt_hir::FunctionType,
        expanded: Vec<CallArg<'_>>,
        span: Span,
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        let mut expanded = self
            .distribute_trailing_list_spread(expanded, &function.params, body)?
            .into_iter();
        let mut args = expanded
            .by_ref()
            .take(function.params.len())
            .map(|argument| self.lower_call_arg(argument, None, body))
            .collect::<Result<Vec<_>, _>>()?;
        self.iterable_arguments_at_slots(&mut args, &function.params, None, body)?;
        self.thread_dropped_arguments(callee, &mut args, expanded, span, body)?;
        Ok(args)
    }

    /// Call through a transparent assertion: `(f as Fn)(..)`.
    pub(in crate::lowering) fn asserted_callee_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_expression: &Expression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let pinned = self.pinned_read(&call.callee, body);
        let mut callee = match pinned {
            Some(read) => read,
            None => self.expression(callee_expression, body)?,
        };
        let mut callee_ty = Self::expr_ty(body, callee);
        // The call is made at the asserted function type: that is the signature
        // the arguments were written against.
        if pinned.is_none()
            && matches!(
                peel(&call.callee, Wrappers::Parens),
                Expression::TSAsExpression(_) | Expression::TSSatisfiesExpression(_)
            )
        {
            let asserted = self.expression(&call.callee, body)?;
            let asserted_ty = Self::expr_ty(body, asserted);
            if matches!(
                self.ctx.krate.types.get(asserted_ty),
                Some(Type::Function(_))
            ) {
                callee = asserted;
                callee_ty = asserted_ty;
            }
        }
        let present_ty =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, callee_ty).0;
        if present_ty != callee_ty {
            callee = self.callee_as_function(callee, present_ty, call, body);
            callee_ty = present_ty;
        }
        let callee_span = self.expression_span(&call.callee);
        callee = self.present_at_object_position(callee, callee_span, body);
        // A callee asserted out of a wider type (`(x as Fn)(..)` over a union)
        // is the assertion's type, so the cast itself is the callee.
        if !matches!(self.ctx.krate.types.get(callee_ty), Some(Type::Function(_)))
            && !self.callable_through_erased_abi(callee_ty)
        {
            callee = self.expression(&call.callee, body)?;
            callee_ty = Self::expr_ty(body, callee);
        }
        let Some(Type::Function(function)) = self.ctx.krate.types.get(callee_ty).cloned() else {
            if self.callable_through_erased_abi(callee_ty) {
                return self.erased_value_call(callee, callee_expression.span(), call, body);
            }
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "asserted call callee must be a function",
            ));
        };
        let args = self.value_call_arguments(&mut callee, &function, call, body)?;
        // A function item referenced as a value is the item itself or its
        // typed closure view (`function_item`).
        let callee_expr = body.expr_at(callee);
        let item = match callee_expr.map(|expr| &expr.kind) {
            Some(ExprKind::Item(item, _)) => Some(*item),
            Some(ExprKind::Closure(closure)) => closure.function_item,
            _ => None,
        };
        let ty = match item {
            Some(item) => {
                self.instantiated_item_value_call_result(item, &function, &args, call, body)?
            }
            None => function.return_ty,
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::ClosureCall { callee, args },
            ty,
            span: self.span(call.span.start, call.span.end),
        }))
    }

    /// The call of a value that is no function in the body being made for the types of a
    /// call: `typeof key === "function" ? key(row) : row[key]` where `key` is a name there.
    /// The test never leads to it, so it goes with its branch
    /// (`smelt_hir::static_calls`). Where it stays, it has no type, and a body that holds
    /// such a value is not kept ([`Self::settles`]).
    fn call_of_no_function(
        &mut self,
        callee: smelt_hir::ExprId,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let given = call.arguments.iter().map(|arg| self.argument(arg, body));
        let args = given.collect::<Result<Vec<_>, _>>()?;
        Ok(body.push_expr(Expr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: self.unknown_type(NotNewErasure::ErasedUpstream),
            span: self.span(call.span.start, call.span.end),
        }))
    }

    /// Whether `expr` is a [`Self::call_of_no_function`].
    pub(in crate::lowering) fn calls_no_function(
        &self,
        expr: smelt_hir::ExprId,
        body: &Body,
    ) -> bool {
        let Some(ExprKind::ClosureCall { callee, .. }) = body.expr_at(expr).map(|own| &own.kind)
        else {
            return false;
        };
        let callee = Self::expr_ty(body, *callee);
        let present = self.optional_receiver_inner_type(callee);
        self.lowered == LoweredBody::Instance
            && !self.erased_or_union_surface(callee)
            && !matches!(self.ctx.krate.types.get(present), Some(Type::Function(_)))
    }

    /// Call a name bound in the current scope.
    pub(in crate::lowering) fn bound_local_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_ident: &oxc::ast::ast::IdentifierReference<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let callee = self.identifier_expression(
            callee_ident.name.as_str(),
            callee_ident.span.start,
            callee_ident.span.end,
            body,
        )?;
        let callee_ty = Self::expr_ty(body, callee);
        let callable_ty = match self.ctx.krate.types.get(callee_ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => callee_ty,
        };
        let Some(Type::Function(function)) = self.ctx.krate.types.get(callable_ty).cloned() else {
            if self.erased_or_union_surface(callee_ty) {
                // The same erased call `erased_value_call` lowers for any
                // other callee shape.
                return self.erased_value_call(callee, callee_ident.span, call, body);
            }
            if self.lowered == LoweredBody::Instance {
                return self.call_of_no_function(callee, call, body);
            }
            return Err(SmeltError::unsupported(
                self.span(callee_ident.span.start, callee_ident.span.end),
                format!(
                    "local `{}` is not callable ({:?})",
                    callee_ident.name,
                    self.ctx.krate.types.get(Self::expr_ty(body, callee))
                ),
            ));
        };
        let mut args = Vec::new();
        for arg in &call.arguments {
            args.push(self.argument(arg, body)?);
        }
        if !Self::call_has_spread_arguments(call) {
            self.iterable_arguments_at_slots(&mut args, &function.params, function.rest, body)?;
        }
        if function
            .params
            .iter()
            .any(|param| self.concrete_type_requires_never_value(*param))
            && !Self::call_has_spread_arguments(call)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "calls through function types with never parameters are not lowered",
            ));
        }
        if Self::call_has_spread_arguments(call) {
            let item_ty = function
                .rest
                .and_then(|index| function.params.get(index).copied())
                .or_else(|| function.params.first().copied())
                .and_then(|param| match self.ctx.krate.types.get(param) {
                    Some(Type::List(item_ty)) => Some(*item_ty),
                    _ => None,
                })
                .unwrap_or_else(|| self.erase_with(ErasureReason::DynamicOperator, "spread call"));
            let spread_args = self.packed_spread_call_arguments(item_ty, call, body)?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCallSpread {
                    callee,
                    args: spread_args,
                },
                ty: function.return_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        Ok(body.push_expr(Expr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: function.return_ty,
            span: self.span(call.span.start, call.span.end),
        }))
    }

    /// Call a name that resolves to no item: a module global or an import.
    ///
    /// The value the name reads is what is called, so a call is never answered
    /// without one.
    pub(in crate::lowering) fn unresolved_callee_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_ident: &oxc::ast::ast::IdentifierReference<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let name = callee_ident.name.as_str();
        if self.module_globals.contains_key(name) || self.names_import_value(name) {
            let mut callee = self.identifier_expression(
                name,
                callee_ident.span.start,
                callee_ident.span.end,
                body,
            )?;
            let callee_ty = Self::expr_ty(body, callee);
            let Some(Type::Function(function)) = self.ctx.krate.types.get(callee_ty).cloned()
            else {
                return self.erased_value_call(callee, callee_ident.span, call, body);
            };
            let args = self.value_call_arguments(&mut callee, &function, call, body)?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall { callee, args },
                ty: function.return_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        Err(SmeltError::unsupported(
            self.span(callee_ident.span.start, callee_ident.span.end),
            format!("unresolved function `{}`", callee_ident.name),
        ))
    }
}
