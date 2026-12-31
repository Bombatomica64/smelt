//! `await` expressions: the awaited value's type, including awaited unions.

use super::super::ModuleBuilder;
use crate::SmeltError;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use oxc::ast::ast::Expression;
use smelt_hir::{
    Absence, AsyncOp, BinOp, Body, ErasureReason, Expr, ExprKind, Literal, Type, type_normalize,
};

impl ModuleBuilder<'_> {
    /// Lower a JavaScript `await` operand into a HIR await, or into the operand
    /// itself when it provably cannot be a thenable.
    ///
    /// Three cases, in order:
    ///
    /// 1. the operand's type is a future — await it and take the future's
    ///    output type;
    /// 2. the operand's type is erased or a union — it may still hold a runtime
    ///    promise, so assert it to a future and await it through the checked
    ///    extraction path, whose runtime helper drains promise chains and
    ///    passes non-thenables through unchanged. The awaited value takes the
    ///    contextual type when there is one and stays erased otherwise;
    /// 3. the operand's type is concrete and not a future — `await v` is `v`.
    ///
    /// No case discards the operand: doing so silently deletes the awaited
    /// computation, and its side effects, from the program.
    ///
    /// Shared by the ordinary expression path and the call-argument path so
    /// both spellings of `await x` lower through one rule.
    pub(in crate::lowering) fn await_expression(
        &mut self,
        await_expr: &oxc::ast::ast::AwaitExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if !self.fn_ctx.is_async {
            return Err(SmeltError::unsupported(
                self.span(await_expr.span.start, await_expr.span.end),
                "await expressions are only lowered inside async functions",
            ));
        }
        // The context describes the resolved value; the operand must therefore
        // produce a future of that value.
        let awaited_hint = type_hint.map(|hint| self.ctx.krate.types.intern(Type::Future(hint)));
        let awaited = self.expression_with_hint(&await_expr.argument, body, awaited_hint)?;
        let span = self.span(await_expr.span.start, await_expr.span.end);
        let value = self.awaited_value(awaited, type_hint, span, body)?;
        Ok(match await_expr.argument.without_parentheses() {
            Expression::CallExpression(call) => {
                self.claimed_call(call, await_expr.span, value, body)
            }
            _ => self.claimed_result(await_expr.span, value, body),
        })
    }

    /// `await awaited`, for an operand already lowered (see
    /// [`Self::await_expression`]).
    pub(in crate::lowering) fn awaited_value(
        &mut self,
        awaited: smelt_hir::ExprId,
        type_hint: Option<smelt_hir::TypeId>,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let awaited_ty = Self::expr_ty(body, awaited);
        if self.optional_future(awaited_ty) {
            return self.lower_in_place(body, span, |this, arena| {
                Ok(this.await_optional_future(awaited, span, arena))
            });
        }
        let Some(ty) = self.future_inner_type(awaited_ty) else {
            // A union with a promise arm needs the await even when the union
            // itself is not an erased surface: `number | Promise<number>` is a
            // concrete tagged enum, and handing the union on unawaited would leave
            // the next read matching only the value arm.
            let awaited_union_ty = self.awaited_union_type(awaited_ty);
            if self.erased_or_union_surface(awaited_ty) || awaited_union_ty.is_some() {
                // A union operand awaits to the join of its arms: `await`
                // unwraps the promise arms and passes the others through. The
                // operand is still asserted to be a future of that join, and the
                // emitter's union-to-future projection turns each value arm into
                // an already-resolved handle -- see
                // `project_union_value`. Without the join the awaited value
                // erased to `SmeltUnknown`, so Hono's
                // `new Response(null, await this.#dispatch(..))` reported an
                // erased init for an operand whose awaited type is one class.
                let resolved_ty = type_hint.or(awaited_union_ty).unwrap_or_else(|| {
                    if matches!(self.ctx.krate.types.get(awaited_ty), Some(Type::Unknown)) {
                        // not a new erasure: the awaited operand is already erased
                        self.unknown_type(NotNewErasure::ErasedUpstream)
                    } else {
                        self.erase_with(ErasureReason::DynamicOperator, "await union")
                    }
                });

                let future_ty = self.ctx.krate.types.intern(Type::Future(resolved_ty));
                let future = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: awaited },
                    ty: future_ty,
                    span: Self::body_expr_span(body, awaited),
                });
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Await(future),
                    ty: resolved_ty,
                    span,
                }));
            }
            return Ok(self.await_settled(awaited, awaited_ty, span, body));
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::Await(awaited),
            ty,
            span,
        }))
    }

    /// The promise an `async` function answers when its body returns `ty`: of
    /// what `ty` settles with, as a promise of a promise does not exist.
    pub(in crate::lowering) fn promise_of(&mut self, ty: smelt_hir::TypeId) -> smelt_hir::TypeId {
        let settled = self.settled_type(ty);
        self.ctx.krate.types.intern(Type::Future(settled))
    }

    /// What `ty` settles with: `T` for a `Promise<T>`, `T | undefined` for a
    /// `Promise<T> | undefined`, and `ty` for what is not a promise.
    pub(in crate::lowering) fn settled_type(&mut self, ty: smelt_hir::TypeId) -> smelt_hir::TypeId {
        let types = &mut self.ctx.krate.types;
        let (present, undefined, null) = type_normalize::peel_optional(types, ty);
        let Some(&Type::Future(settled)) = types.get(present) else {
            return ty;
        };
        [(null, Absence::Null), (undefined, Absence::Undefined)]
            .into_iter()
            .filter(|(admitted, _)| *admitted)
            .fold(settled, |inner, (_, absence)| {
                type_normalize::optional_with(types, inner, absence)
            })
    }

    /// Whether `ty` is a promise that may be absent (`Promise<T> | undefined`,
    /// `Promise<T> | null`, or both).
    fn optional_future(&self, ty: smelt_hir::TypeId) -> bool {
        let (present, undefined, null) = type_normalize::peel_optional(&self.ctx.krate.types, ty);
        (undefined || null) && self.future_inner_type(present).is_some()
    }

    /// `await value` for a promise that may be absent
    /// ([`Self::optional_future`]): the promise is awaited where there is one.
    /// An absent value is awaited too, as any value that is not a promise is:
    /// the function suspends for one job turn on every way.
    fn await_optional_future(
        &mut self,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value_ty = Self::expr_ty(body, value);
        let types = &mut self.ctx.krate.types;
        let (future_ty, undefined, null) = type_normalize::peel_optional(types, value_ty);
        let settled_ty = self.future_inner_type(future_ty).unwrap_or(future_ty);
        let ty = self.settled_type(value_ty);
        let local = self.awaited_local(value, span, body);
        let read = |arena: &mut Body| {
            arena.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: value_ty,
                span,
            })
        };
        let present = read(body);
        let future = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: present },
            ty: future_ty,
            span,
        });
        let mut answer = body.push_expr(Expr {
            kind: ExprKind::Await(future),
            ty: settled_ty,
            span,
        });
        for (admitted, absence, literal) in [
            (null, Absence::Null, Literal::None),
            (undefined, Absence::Undefined, Literal::Undefined),
        ] {
            if !admitted {
                continue;
            }
            let none_ty = self.ctx.krate.types.intern(Type::None(absence));
            let none = |arena: &mut Body| {
                arena.push_expr(Expr {
                    kind: ExprKind::Literal(literal.clone()),
                    ty: none_ty,
                    span,
                })
            };
            let compared = none(body);
            let tested = read(body);
            let cond = body.push_expr(Expr {
                kind: ExprKind::BinOp {
                    op: BinOp::JsStrictEq,
                    lhs: tested,
                    rhs: compared,
                },
                ty: self.ctx.krate.types.intern(Type::Bool),
                span,
            });
            let absent = none(body);
            let then_expr = self.await_settled(absent, ty, span, body);
            answer = body.push_expr(Expr {
                kind: ExprKind::Conditional {
                    cond,
                    then_expr,
                    else_expr: answer,
                },
                ty,
                span,
            });
        }
        answer
    }

    /// The local an awaited value is read from: its own when it is one already,
    /// as nothing runs between the reads, else a new one that holds it.
    fn awaited_local(
        &mut self,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::LocalId {
        if let Some(&ExprKind::Local(local)) = body.expr_at(value).map(|expr| &expr.kind) {
            return local;
        }
        let ty = Self::expr_ty(body, value);
        let local = body.push_local(smelt_hir::LocalDecl {
            name: Some(self.intern_synthesized_name("smelt_awaited")),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(smelt_hir::Pattern::Binding(local));
        let value = Some(value);
        self.push_stmt_to_sink(body, smelt_hir::Stmt::Let { pat, ty, value });
        local
    }

    /// `await value` for a value that is not a promise, answering `ty`: it is
    /// `await Promise.resolve(value)`, one job turn, so code queued before it
    /// runs first (Node resumes after the microtasks already queued).
    fn await_settled(
        &mut self,
        value: smelt_hir::ExprId,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let duration = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(0.0)),
            ty: self.ctx.krate.types.intern(Type::Float),
            span,
        });
        let future = body.push_expr(Expr {
            kind: ExprKind::AsyncOp {
                op: AsyncOp::Resolve,
                args: vec![duration, value],
            },
            ty: self.ctx.krate.types.intern(Type::Future(ty)),
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Await(future),
            ty,
            span,
        })
    }

    /// Return the type `await` produces for a union operand.
    ///
    /// `await` unwraps each promise arm and passes every other arm through
    /// unchanged, then joins: `Response | Promise<Response>` awaits to
    /// `Response`, and `A | Promise<B>` awaits to `A | B`. Hono's
    /// `new Response(null, await this.#dispatch(..))` is the first shape, and
    /// without this it erased to `SmeltUnknown` -- so the value was reported as
    /// erased for an operand whose awaited type is one named class.
    ///
    /// `None` when the operand is not a union, when no arm is a promise (there
    /// is nothing to unwrap, and `await` on a plain value answers it unchanged),
    /// or when any arm is itself erased: joining an erased arm answers `Unknown`
    /// anyway, and the existing fallback already says so.
    fn awaited_union_type(&mut self, ty: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(ty).cloned() else {
            return None;
        };
        if !members
            .iter()
            .any(|member| self.future_inner_type(*member).is_some())
        {
            return None;
        }
        let mut resolved: Vec<smelt_hir::TypeId> = Vec::new();
        for member in members {
            let inner = self.future_inner_type(member).unwrap_or(member);
            if matches!(
                self.ctx.krate.types.get(inner),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_))
            ) {
                return None;
            }
            if !resolved.contains(&inner) {
                resolved.push(inner);
            }
        }
        match resolved.as_slice() {
            [] => None,
            [single] => Some(*single),
            // An arm may be a union itself: `A | Promise<A | B>` gives `A | B`.
            _ => Some(self.union_with_lists_kept(&resolved)),
        }
    }
}
