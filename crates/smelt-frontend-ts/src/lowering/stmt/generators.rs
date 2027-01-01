//! Generators: `yield`, `yield*` and `generator.next(..)`.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{Argument, Expression};
use smelt_hir::{
    Body, Expr, ExprKind, GeneratorResumeKind, Literal, LocalDecl, Pattern, Stmt, Type,
};

impl ModuleBuilder<'_> {
    /// Lower a generator suspension point while preserving its concrete yield type.
    pub(in crate::lowering) fn generator_yield_statement(
        &mut self,
        yield_expr: &oxc::ast::ast::YieldExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let Some(generator) = self.fn_ctx.generator else {
            return Ok(false);
        };
        if yield_expr.delegate {
            let delegate = self.generator_delegate_expression(yield_expr, body)?;
            body.push_stmt_to_block(block, Stmt::Expr(delegate));
            return Ok(true);
        }
        let value = self.yielded_operand(yield_expr, generator.is_async, body)?;
        let yielded = if matches!(
            self.ctx.krate.types.get(generator.yield_ty),
            Some(Type::Unknown)
        ) {
            // Preserve the concrete expression while an unannotated generator
            // signature is being inferred after body lowering.
            value
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty: generator.yield_ty,
                span: self.span(yield_expr.span.start, yield_expr.span.end),
            })
        };
        let suspend = body.push_expr(Expr {
            kind: ExprKind::GeneratorYield { value: yielded },
            // The MIR temporary retains `next_ty` even when the source statement
            // discards it, allowing every suspension in one producer to share
            // genawaiter's single typed resume channel.
            ty: generator.next_ty,
            span: self.span(yield_expr.span.start, yield_expr.span.end),
        });
        body.push_stmt_to_block(block, Stmt::Expr(suspend));
        Ok(true)
    }

    /// The value a `yield` hands out: its operand, or `undefined` without one.
    /// An async generator awaits it first, as it awaits what it returns.
    fn yielded_operand(
        &mut self,
        yield_expr: &oxc::ast::ast::YieldExpression<'_>,
        is_async: bool,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(yield_expr.span.start, yield_expr.span.end);
        let value = if let Some(argument) = &yield_expr.argument {
            self.expression(argument, body)?
        } else {
            let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
            body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty: none_ty,
                span,
            })
        };
        if is_async {
            self.awaited_value(value, None, span, body)
        } else {
            Ok(value)
        }
    }

    /// Lower a yield used as an expression, retaining the caller-provided resume type.
    pub(in crate::lowering) fn generator_yield_expression(
        &mut self,
        yield_expr: &oxc::ast::ast::YieldExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let generator = self.fn_ctx.generator.ok_or_else(|| {
            SmeltError::unsupported(
                self.span(yield_expr.span.start, yield_expr.span.end),
                "yield is only valid inside a generator",
            )
        })?;
        let value = self.yielded_operand(yield_expr, generator.is_async, body)?;
        let yielded = if matches!(
            self.ctx.krate.types.get(generator.yield_ty),
            Some(Type::Unknown)
        ) {
            value
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty: generator.yield_ty,
                span: self.span(yield_expr.span.start, yield_expr.span.end),
            })
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::GeneratorYield { value: yielded },
            ty: generator.next_ty,
            span: self.span(yield_expr.span.start, yield_expr.span.end),
        }))
    }

    /// Lower expression-position `yield*` as a typed resume/forward/complete operation.
    pub(in crate::lowering) fn generator_delegate_expression(
        &mut self,
        yield_expr: &oxc::ast::ast::YieldExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(argument) = &yield_expr.argument else {
            return Err(SmeltError::unsupported(
                self.span(yield_expr.span.start, yield_expr.span.end),
                "yield* requires a delegated generator value",
            ));
        };
        let value = self.expression(argument, body)?;
        let value_ty = Self::expr_ty(body, value);
        let span = self.span(yield_expr.span.start, yield_expr.span.end);
        let outer_is_async = self
            .fn_ctx
            .generator
            .is_some_and(|generator| generator.is_async);
        let outer_yield_ty = self
            .fn_ctx
            .generator
            .map(|generator| generator.yield_ty)
            .ok_or_else(|| {
                SmeltError::unsupported(span, "yield* is only valid inside a generator")
            })?;
        let generator =
            if let Some(&Type::Generator { is_async, .. }) = self.ctx.krate.types.get(value_ty) {
                if is_async && !outer_is_async {
                    return Err(SmeltError::unsupported(
                        span,
                        "a synchronous generator cannot delegate to an AsyncGenerator",
                    ));
                }
                value
            } else if self.ctx.krate.types.get(value_ty) == Some(&Type::Unknown) {
                // An untyped value is asked for its iterator when it runs. What
                // that is sent and answers is untyped too.
                let types = (outer_yield_ty, value_ty);
                self.untyped_iterator(value, types, outer_is_async, span, body)
            } else if let Some(iterator) = self.delegated_union(value, span, body)? {
                iterator
            } else if let Some(Type::Union(arms)) = self.ctx.krate.types.get(value_ty).cloned() {
                return self.delegated_arms(value, &arms, outer_yield_ty, span, body);
            } else if matches!(
                self.ctx.krate.types.get(value_ty),
                Some(Type::List(_) | Type::Set(_) | Type::String | Type::Tuple(_))
            ) {
                self.delegated_collection(value, outer_yield_ty, span, body)?
            } else if let Some(iterator) = self.iterable_thunk_call(value, span, body) {
                // An `Iterable<T>` value delegates to the iterator its thunk
                // answers (module `iterable_values`); its completion is
                // `undefined`.
                iterator
            } else {
                // TypeScript's iterable protocol delegates through the
                // well-known `Symbol.iterator` member. Computed-key lowering
                // gives that member a stable synthetic name, so resolve it
                // through the same general class/interface member lookup used
                // by ordinary method calls rather than recognizing a source
                // library or concrete class.
                let mut candidates = Vec::new();
                if outer_is_async {
                    candidates.push(self.intern_symbol_key("__smelt_symbol_async_iterator"));
                }
                candidates.push(self.intern_symbol_key("__smelt_symbol_iterator"));
                let mut resolved = None;
                for iterator in candidates {
                    let Ok(iterator_ty) = self.class_field_type(value_ty, iterator) else {
                        continue;
                    };
                    let Some(Type::Function(iterator_fn)) =
                        self.ctx.krate.types.get(iterator_ty).cloned()
                    else {
                        continue;
                    };
                    let generator_ty = iterator_fn.return_ty;
                    let Some(Type::Generator {
                        is_async,
                        yield_ty,
                        return_ty,
                        ..
                    }) = self.ctx.krate.types.get(generator_ty).cloned()
                    else {
                        continue;
                    };
                    if !is_async || outer_is_async {
                        resolved = Some((iterator, generator_ty, (yield_ty, return_ty)));
                        break;
                    }
                }
                // An `[Symbol.iterator]()` that answers a hand-written iterator
                // (a class instance, `return this`) is driven through the
                // carrier over its protocol methods, which forwards what the
                // outer generator receives (`next(v)`, `throw(e)`, `return(v)`).
                if resolved.is_none()
                    && let Some(generator) = self.iteration_generator(value, span, body)?
                {
                    return self.delegated_generator(generator, outer_yield_ty, span, body);
                }
                let Some((iterator, generator_ty, types)) = resolved else {
                    return Err(SmeltError::unsupported(
                        span,
                        format!(
                            "yield* requires a typed sync or async iterator method (received {:?})",
                            self.ctx.krate.types.get(value_ty),
                        ),
                    ));
                };
                let generator = body.push_expr(Expr {
                    kind: ExprKind::Method {
                        receiver: value,
                        method: iterator,
                        args: Vec::new(),
                        type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
                    },
                    ty: generator_ty,
                    span,
                });
                return Ok(self.delegation_steps(generator, types, outer_yield_ty, span, body));
            };
        self.delegated_generator(generator, outer_yield_ty, span, body)
    }

    /// `yield*` of `generator`, a value of a generator type.
    fn delegated_generator(
        &mut self,
        generator: smelt_hir::ExprId,
        outer_yield_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(&Type::Generator {
            yield_ty,
            return_ty,
            ..
        }) = self.ctx.krate.types.get(Self::expr_ty(body, generator))
        else {
            return Err(SmeltError::unsupported(
                span,
                "yield* requires a typed iterable",
            ));
        };
        // `yield* xs.keys()` in a generator of numbers: an index is one.
        let index_as_number = matches!(
            (
                self.ctx.krate.types.get(yield_ty),
                self.ctx.krate.types.get(outer_yield_ty)
            ),
            (Some(Type::Int), Some(Type::Float))
        );
        if !index_as_number && !self.type_assignable_to(yield_ty, outer_yield_ty) {
            return Err(SmeltError::unsupported(
                span,
                "yield* item type is not assignable to the outer yield type",
            ));
        }
        let types = (yield_ty, return_ty);
        Ok(self.delegation_steps(generator, types, outer_yield_ty, span, body))
    }

    /// The built-in iterator `yield*` delegates to for an array, a tuple, a set
    /// or a string. A tuple's is the one of its items in an array.
    fn delegated_collection(
        &mut self,
        value: smelt_hir::ExprId,
        outer_yield_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value_ty = Self::expr_ty(body, value);
        let iterated = if let Some(Type::Tuple(items)) = self.ctx.krate.types.get(value_ty).cloned()
        {
            let mut listed = Vec::with_capacity(items.len());
            for (index, item_ty) in items.into_iter().enumerate() {
                if !self.type_assignable_to(item_ty, outer_yield_ty) {
                    return Err(SmeltError::unsupported(
                        span,
                        "yield* item type is not assignable to the outer yield type",
                    ));
                }
                let item = body.push_expr(Expr {
                    kind: ExprKind::TupleIndex {
                        tuple: value,
                        index,
                    },
                    ty: item_ty,
                    span,
                });
                listed.push(body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: item },
                    ty: outer_yield_ty,
                    span,
                }));
            }
            let ty = self.ctx.krate.types.intern(Type::List(outer_yield_ty));
            body.push_expr(Expr {
                kind: ExprKind::ListLit(listed),
                ty,
                span,
            })
        } else {
            value
        };
        self.fresh_iterator(iterated, span, body)?
            .ok_or_else(|| SmeltError::unsupported(span, "yield* requires a typed iterable"))
    }

    /// `yield*` of the union `value`, some arm of which is a generator that
    /// returns a value: the delegation to the arm that `value` holds, which
    /// answers what that arm does.
    fn delegated_arms(
        &mut self,
        value: smelt_hir::ExprId,
        arms: &[smelt_hir::TypeId],
        outer_yield_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let mut delegations = Vec::with_capacity(arms.len());
        for arm in arms {
            let held = body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value,
                    target: *arm,
                },
                ty: *arm,
                span,
            });
            let is_generator =
                matches!(self.ctx.krate.types.get(*arm), Some(Type::Generator { .. }));
            let iterator = if is_generator {
                held
            } else {
                self.delegated_collection(held, outer_yield_ty, span, body)?
            };
            delegations.push((
                *arm,
                self.delegated_generator(iterator, outer_yield_ty, span, body)?,
            ));
        }
        let returned = delegations
            .iter()
            .map(|(_, delegation)| Self::expr_ty(body, *delegation))
            .collect();
        let return_ty = self.joined_inferred_type(returned);
        // The last arm is what is left when no test before it passed.
        let last = delegations.pop().map(|(_, delegation)| delegation);
        let chosen = delegations
            .into_iter()
            .rev()
            .fold(last, |otherwise, (arm, delegation)| {
                let holds_arm = body.push_expr(Expr {
                    kind: ExprKind::UnionArmTest {
                        value,
                        arms: vec![arm],
                    },
                    ty: bool_ty,
                    span,
                });
                otherwise.map(|else_expr| {
                    body.push_expr(Expr {
                        kind: ExprKind::Conditional {
                            cond: holds_arm,
                            then_expr: delegation,
                            else_expr,
                        },
                        ty: return_ty,
                        span,
                    })
                })
            });
        chosen.ok_or_else(|| SmeltError::unsupported(span, "yield* requires a typed iterable"))
    }

    /// `yield* generator`, as ECMA-262 states it (each step of an asynchronous
    /// one awaited):
    /// a block expression
    ///
    /// ```text
    /// { const d = generator;
    ///   let step = d.next();
    ///   while (!step.done) step = <yield step.value, delegating to d>;
    ///   step.value }
    /// ```
    ///
    /// Each suspension (HIR `GeneratorYieldDelegated`) forwards the command
    /// the outer generator is resumed with to `d`: `next(v)` and `throw(e)`
    /// answer `d`'s next step, and a `return(v)` that `d` completes ends the
    /// outer generator through its `finally` blocks, as a `return` there
    /// would. The first `d.next()` carries no value, as `yield*`'s does.
    fn delegation_steps(
        &mut self,
        generator: smelt_hir::ExprId,
        (yield_ty, return_ty): (smelt_hir::TypeId, smelt_hir::TypeId),
        outer_yield_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let generator_ty = Self::expr_ty(body, generator);
        let step_ty = self.ctx.krate.types.intern(Type::GeneratorResult {
            yield_ty,
            return_ty,
        });
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let block = body.push_block(span);
        let local = |this: &mut Self, arena: &mut Body, name: &str, ty, mutable| {
            let symbol = this.intern_synthesized_name(name);
            arena.push_local(LocalDecl {
                name: Some(symbol),
                ty,
                mutable,
                span,
            })
        };
        let read = |arena: &mut Body, of, ty| {
            arena.push_expr(Expr {
                kind: ExprKind::Local(of),
                ty,
                span,
            })
        };
        let delegate = local(self, body, "__smelt_delegate", generator_ty, false);
        let delegate_pat = body.push_pattern(Pattern::Binding(delegate));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: delegate_pat,
                ty: generator_ty,
                value: Some(generator),
            },
        );
        let step = local(self, body, "__smelt_delegate_step", step_ty, true);
        let first_receiver = read(body, delegate, generator_ty);
        let first = self.awaited_resume(
            first_receiver,
            GeneratorResumeKind::Next,
            step_ty,
            span,
            body,
        );
        let step_pat = body.push_pattern(Pattern::Binding(step));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: step_pat,
                ty: step_ty,
                value: Some(first),
            },
        );
        // `while (!step.done) step = yield step.value (delegating to d);`
        let tested = read(body, step, step_ty);
        let done = body.push_expr(Expr {
            kind: ExprKind::GeneratorDone { result: tested },
            ty: bool_ty,
            span,
        });
        let open = body.push_expr(Expr {
            kind: ExprKind::UnaryOp {
                op: smelt_hir::UnaryOp::Not,
                operand: done,
            },
            ty: bool_ty,
            span,
        });
        let steps = body.push_block(span);
        let yielded_step = read(body, step, step_ty);
        let step_value = body.push_expr(Expr {
            kind: ExprKind::GeneratorValue {
                result: yielded_step,
            },
            ty: yield_ty,
            span,
        });
        // As a `yield` does: the value at the outer yield type, unless that
        // is still being inferred from the body.
        let exposed = if yield_ty == outer_yield_ty
            || matches!(
                self.ctx.krate.types.get(outer_yield_ty),
                Some(Type::Unknown)
            ) {
            step_value
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: step_value },
                ty: outer_yield_ty,
                span,
            })
        };
        let forwarded_to = read(body, delegate, generator_ty);
        let suspend = body.push_expr(Expr {
            kind: ExprKind::GeneratorYieldDelegated {
                delegate: forwarded_to,
                value: exposed,
            },
            ty: step_ty,
            span,
        });
        let target = read(body, step, step_ty);
        body.push_stmt_to_block(
            steps,
            Stmt::Assign {
                target,
                value: suspend,
            },
        );
        body.push_stmt_to_block(
            block,
            Stmt::While {
                cond: open,
                body: steps,
            },
        );
        let completed_step = read(body, step, step_ty);
        let completion = body.push_expr(Expr {
            kind: ExprKind::GeneratorValue {
                result: completed_step,
            },
            ty: return_ty,
            span,
        });
        if let Some(slot) = usize::try_from(block.0)
            .ok()
            .and_then(|index| body.blocks.get_mut(index))
        {
            slot.tail = Some(completion);
        }
        body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty: return_ty,
            span,
        })
    }

    /// Lower a generator `next`, `return`, or `throw` call, resuming the generator.
    pub(in crate::lowering) fn generator_next_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // `it.return!(v)` / `it.throw!(e)`: the iterator interfaces declare
        // both optional, so a typed call asserts them present.
        let callee = match &call.callee {
            Expression::TSNonNullExpression(asserted) => &asserted.expression,
            callee => callee,
        };
        let Expression::StaticMemberExpression(member) = callee else {
            return Ok(None);
        };
        let method = member.property.name.as_str();
        if !matches!(method, "next" | "return" | "throw") || call.arguments.len() > 1 {
            return Ok(None);
        }
        let generator = self.expression(&member.object, body)?;
        let generator_ty = Self::expr_ty(body, generator);
        let Some(Type::Generator {
            is_async,
            yield_ty,
            return_ty,
            next_ty,
        }) = self.ctx.krate.types.get(generator_ty).cloned()
        else {
            return Ok(None);
        };
        let result_ty = self.ctx.krate.types.intern(Type::GeneratorResult {
            yield_ty,
            return_ty,
        });
        let ty = if is_async {
            self.ctx.krate.types.intern(Type::Future(result_ty))
        } else {
            result_ty
        };
        let value = call
            .arguments
            .first()
            .and_then(Argument::as_expression)
            .map(|argument| self.expression(argument, body))
            .transpose()?;
        let kind = match method {
            "next" => GeneratorResumeKind::Next,
            "return" => GeneratorResumeKind::Return,
            "throw" => GeneratorResumeKind::Throw,
            _ => unreachable!(),
        };
        let expected_ty = match kind {
            GeneratorResumeKind::Next => Some(next_ty),
            GeneratorResumeKind::Return => Some(return_ty),
            GeneratorResumeKind::Throw => None,
        };
        if let (Some(value), Some(expected_ty)) = (value, expected_ty)
            && !self.type_assignable_to(Self::expr_ty(body, value), expected_ty)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "generator protocol value is not assignable to its declared type",
            ));
        }
        if matches!(kind, GeneratorResumeKind::Throw) && value.is_none() {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "generator throw requires an error value",
            ));
        }
        // A built-in iterator has no `throw`, and calling it does throw.
        let builtin =
            !matches!(kind, GeneratorResumeKind::Throw) && Self::builtin_iterator(generator, body);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::GeneratorNext {
                generator,
                value,
                kind,
                builtin,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }
}
