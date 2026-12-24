//! `Function.prototype.bind` and partial application of a nested call.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::RestParam;
use crate::lowering::expr::array_literals::SpreadPiece;
use crate::lowering::spread_arguments::CallArg;
use oxc::ast::ast::{CallExpression, Expression};
use smelt_hir::{
    Body, CaptureMode, ClosureCapture, Expr, ExprKind, FunctionLength, FunctionType, LocalDecl,
    Param, Pattern, Span, Stmt, Type,
};

/// One argument a `bind` call binds, evaluated.
struct BoundArgument {
    /// The outer local that holds it.
    source_local: smelt_hir::LocalId,
    /// That local's name.
    symbol: smelt_hir::Symbol,
    /// Its type.
    ty: smelt_hir::TypeId,
    /// Whether it is a list whose elements are bound to a rest parameter.
    spread: bool,
}

impl ModuleBuilder<'_> {
    /// Lower `callable.bind(this_arg, ...bound)` into a closure with captured arguments.
    ///
    /// JavaScript `Function.prototype.bind` produces a new callable value. Smelt
    /// models the callable value directly: the generated closure captures the
    /// original callee plus each bound argument, then forwards the remaining
    /// parameters when the closure is called.
    pub(in crate::lowering) fn function_bind_call(
        &mut self,
        call: &CallExpression<'_>,
        outer_body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if member.property.name != "bind" {
            return Ok(None);
        }
        let receiver = self.expression(&member.object, outer_body)?;
        let receiver_ty = Self::expr_ty(outer_body, receiver);
        let Some(function_ty) = self.function_member_type(receiver_ty) else {
            return Ok(None);
        };
        let Some(Type::Function(function)) = self.ctx.krate.types.get(function_ty).cloned() else {
            return Ok(None);
        };
        let span = self.span(call.span.start, call.span.end);
        // `bind`'s leading operand is the receiver, not a bound argument. Bind it as the receiver installed for every call of the resulting
        // callable, which is exactly what `Function.prototype.bind` specifies.
        let receiver = match call.arguments.first() {
            Some(argument) => {
                let this_arg = self.argument(argument, outer_body)?;
                self.bind_this_receiver(receiver, this_arg, outer_body, span)
            }
            None => receiver,
        };
        let callee_symbol = self.intern_synthesized_name("__smelt_bind_callee");
        let callee_local =
            self.capture_bind_value(receiver, function_ty, callee_symbol, span, outer_body);
        let rest = self.list_rest_param(&function);
        let (bound, bound_arguments) =
            self.capture_bound_arguments(call, &function, rest, span, outer_body)?;
        let signature = Self::unbound_signature(&function, rest, bound.len());
        let mut closure_body = Body::new(None, span);
        let mut captures = Vec::new();
        let callee_body_local = Self::push_bind_capture_local(
            callee_local,
            callee_symbol,
            function_ty,
            span,
            &mut closure_body,
            &mut captures,
        );
        let mut call_args = Vec::new();
        for argument in &bound {
            let body_local = Self::push_bind_capture_local(
                argument.source_local,
                argument.symbol,
                argument.ty,
                span,
                &mut closure_body,
                &mut captures,
            );
            call_args.push(closure_body.push_expr(Expr {
                kind: ExprKind::Local(body_local),
                ty: argument.ty,
                span,
            }));
        }
        let closure_params =
            self.unbound_params(&signature.params, span, &mut closure_body, &mut call_args);
        if let Some(list) = rest
            && let Some(bound_elements) = bound.get(list.index..).filter(|own| !own.is_empty())
        {
            let elements = call_args.split_off(list.index);
            let joined = self.joined_rest(
                &elements,
                bound_elements,
                list,
                call.span,
                &mut closure_body,
            )?;
            call_args.push(joined);
        }

        let callee = closure_body.push_expr(Expr {
            kind: ExprKind::Local(callee_body_local),
            ty: function_ty,
            span,
        });
        let call_expr = closure_body.push_expr(Expr {
            kind: ExprKind::ClosureCall {
                callee,
                args: call_args,
            },
            ty: function.return_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(call_expr)));
        let body_id = self.ctx.krate.push_body(closure_body);
        Ok(Some(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: closure_params,
                rest: signature.rest,
                required_params: signature.required_params,
                return_ty: function.return_ty,
                captures,
                body: body_id,
                name: None,
                length: Some(FunctionLength::Bound {
                    arguments: bound_arguments,
                }),
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty: self.ctx.krate.types.intern(Type::Function(signature)),
            span,
        })))
    }

    /// Evaluate the arguments `call`, a `bind`, binds, each into a local the
    /// closure captures; also how many there are.
    ///
    /// `bind`'s own first argument is `this`; the bound ones follow. A rest
    /// parameter takes any number of them, and one past the last parameter of a
    /// function without a rest is evaluated and never passed.
    fn capture_bound_arguments(
        &mut self,
        call: &CallExpression<'_>,
        function: &FunctionType,
        rest: Option<RestParam>,
        span: Span,
        body: &mut Body,
    ) -> Result<(Vec<BoundArgument>, usize), SmeltError> {
        let written = call.arguments.get(1..).unwrap_or_default();
        let arguments = self.expanded_call_arguments(written, body)?;
        let count = arguments.len();
        let accepted = if rest.is_some() {
            count
        } else {
            count.min(function.params.len())
        };
        let mut remaining = arguments.into_iter();
        let mut bound = Vec::new();
        for (index, argument) in remaining.by_ref().take(accepted).enumerate() {
            let rest_list = rest.filter(|list| index >= list.index);
            let is_spread = matches!(argument, CallArg::UnexpandedSpread(_));
            let param_ty = rest_list.map_or_else(
                || function.params.get(index).copied(),
                |list| Some(list.item_ty),
            );
            let lowered = self.lower_call_arg(argument, param_ty, body)?;
            // A spread list is read when `bind` is called, and its elements are
            // bound: the closure keeps a list of its own.
            let (value, spread) = match rest_list {
                Some(list) if is_spread => {
                    let list_ty = self.ctx.krate.types.intern(Type::List(list.item_ty));
                    let pieces = [SpreadPiece::Spread(lowered, call.span)];
                    let copied =
                        self.list_from_spread_pieces(&pieces, Some(list_ty), call.span, body)?;
                    (copied, true)
                }
                Some(_) | None => (lowered, false),
            };
            let ty = Self::expr_ty(body, value);
            let symbol = self.intern_synthesized_name(&format!("__smelt_bind_arg_{index}"));
            bound.push(BoundArgument {
                source_local: self.capture_bind_value(value, ty, symbol, span, body),
                symbol,
                ty,
                spread,
            });
        }
        self.evaluate_unpassed_arguments(remaining, body)?;
        Ok((bound, count))
    }

    /// The signature of `function` with its first `bound` arguments bound. A
    /// rest parameter stays one however many of its elements are bound.
    fn unbound_signature(
        function: &FunctionType,
        rest: Option<RestParam>,
        bound: usize,
    ) -> FunctionType {
        let filled = rest.map_or(bound, |list| bound.min(list.index));
        FunctionType {
            params: function.params.iter().copied().skip(filled).collect(),
            rest: function.rest.and_then(|index| index.checked_sub(filled)),
            required_params: function
                .required_params
                .map(|required| required.saturating_sub(filled)),
            mutable_params: Vec::new(),
            return_ty: function.return_ty,
            is_async: function.is_async,
            may_throw: function.may_throw,
        }
    }

    /// Declare the parameters a bound function leaves to its caller, each read
    /// as the next of `call_args`.
    fn unbound_params(
        &mut self,
        params: &[smelt_hir::TypeId],
        span: Span,
        body: &mut Body,
        call_args: &mut Vec<smelt_hir::ExprId>,
    ) -> Vec<Param> {
        params
            .iter()
            .enumerate()
            .map(|(index, &ty)| {
                let name = self.synthetic_param_symbol(index);
                let local = body.push_local(LocalDecl {
                    name: Some(name),
                    ty,
                    mutable: false,
                    span,
                });
                body.params.push(local);
                call_args.push(body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty,
                    span,
                }));
                Param {
                    name,
                    local,
                    ty,
                    span,
                }
            })
            .collect()
    }

    /// The one list a rest parameter takes: its `bound` elements, then the
    /// caller's own list, all read by `elements` in that order.
    fn joined_rest(
        &mut self,
        elements: &[smelt_hir::ExprId],
        bound: &[BoundArgument],
        list: RestParam,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let spreads = bound.iter().map(|argument| argument.spread).chain([true]);
        let pieces: Vec<SpreadPiece> = elements
            .iter()
            .zip(spreads)
            .map(|(&element, spread)| {
                if spread {
                    SpreadPiece::Spread(element, span)
                } else {
                    SpreadPiece::Item(element)
                }
            })
            .collect();
        let list_ty = self.ctx.krate.types.intern(Type::List(list.item_ty));
        self.list_from_spread_pieces(&pieces, Some(list_ty), span, body)
    }

    /// Store a bind component in an outer local so a generated closure can capture it.
    pub(in crate::lowering) fn capture_bind_value(
        &self,
        value: smelt_hir::ExprId,
        ty: smelt_hir::TypeId,
        symbol: smelt_hir::Symbol,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::LocalId {
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        let stmt = Stmt::Let {
            pat,
            ty,
            value: Some(value),
        };
        self.push_stmt_to_sink(body, stmt);
        local
    }

    /// Add one captured bind component to a generated closure body.
    pub(in crate::lowering) fn push_bind_capture_local(
        source_local: smelt_hir::LocalId,
        symbol: smelt_hir::Symbol,
        ty: smelt_hir::TypeId,
        span: Span,
        closure_body: &mut Body,
        captures: &mut Vec<ClosureCapture>,
    ) -> smelt_hir::LocalId {
        let body_local = closure_body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: false,
            span,
        });
        captures.push(ClosureCapture {
            source_local,
            body_local: Some(body_local),
            symbol,
            ty,
            mode: CaptureMode::ByRef,
        });
        body_local
    }
}
