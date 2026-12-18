//! Calls through an optional link: `receiver?.m(args)`, `receiver.m?.(args)`
//! and `receiver?.m?.(args)`.
//!
//! JavaScript tests the link once: a nullish receiver (or, for `?.()`, a
//! nullish callee) makes the whole call `undefined` and its arguments are not
//! evaluated; otherwise the call runs on the same receiver. Two families are
//! lowered here:
//!
//! - a receiver whose PRESENT type keys a builtin rule (`string | undefined`,
//!   a record's `Object.prototype` call): the call is lowered once with the
//!   receiver narrowed to that type and wrapped as `present ? call : undefined`;
//! - an ERASED receiver or callee: tag tests on the tested value, the call in
//!   the present arm.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use oxc::ast::ast::Expression;
use smelt_hir::{Body, Expr, ExprKind, Type};
use std::collections::HashMap;

impl ModuleBuilder<'_> {
    /// Lower `local?.method(..)` on an absent-able STRING or ARRAY local.
    ///
    /// The builtin method handlers are keyed on the receiver's static type, and
    /// `string | undefined` is not `string`, so `base?.at(-1)` fell through to
    /// a field read of `at` and called a default callback (`null`), and
    /// `s?.indexOf('x')` was rejected outright (Hono's `mergePath`). The call
    /// is instead lowered once with the local narrowed to its present type —
    /// the handler sees an ordinary `string` receiver — and wrapped as
    /// `local present ? call : undefined`, which is exactly what `?.` means.
    pub(in crate::lowering) fn optional_builtin_receiver_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        if !member.optional {
            return Ok(None);
        }
        let Expression::Identifier(object) = &member.object else {
            return self.optional_builtin_receiver_value_call(call, member, body);
        };
        let name = object.name.as_str();
        let Some(local) = self.scope.lookup(name) else {
            return Ok(None);
        };
        // Decided from the local's (narrowed) type WITHOUT lowering the
        // receiver, so a call this rule declines lowers exactly as before.
        let local_ty = self
            .scope
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(local_ty).cloned() else {
            return Ok(None);
        };
        if !self.optional_receiver_rule_applies(inner, call) {
            return Ok(None);
        }
        let receiver = self.expression(&member.object, body)?;
        let fact = HashMap::from([(name.to_owned(), inner)]);
        let lowered = self.with_narrowing(Some(fact), |this| this.call_expression(call, body));
        let op = lowered?;
        Ok(Some(self.wrap_optional_receiver_method(
            receiver, op, call.span, body,
        )))
    }

    /// Whether a call through `?.` on a receiver whose present type is `ty`
    /// is lowered by narrowing the receiver to `ty` and wrapping the call
    /// (`optional_builtin_receiver_call`): the builtin method handlers keyed
    /// on `ty` ([`Self::builtin_keyed_receiver_type`]), and a record's
    /// `Object.prototype` call (`maybe?.toString()`, see
    /// `record_object_prototype_call`), which names no own property of the
    /// record and so has no field to read off it.
    fn optional_receiver_rule_applies(
        &mut self,
        ty: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> bool {
        if self.builtin_keyed_receiver_type(ty) {
            return true;
        }
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return false;
        };
        let property = member.property.name.as_str();
        if !call.arguments.is_empty()
            || !matches!(property, "toString" | "toLocaleString" | "valueOf")
            || !matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(..)))
        {
            return false;
        }
        let method = self.intern_source_name(property);
        !self.receiver_owns_member(ty, method)
    }

    /// Whether the builtin method handlers are keyed on a receiver of type
    /// `ty`: a string, an array or tuple, or a regex match value (an array
    /// with extra properties, viewed as one by [`Self::match_array_view`]).
    fn builtin_keyed_receiver_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::String | Type::List(_) | Type::Tuple(_)) => true,
            Some(Type::Class { name, .. }) => {
                self.match_stdlib_class(*name) == Some(smelt_stdlib::StdlibClass::Match)
            }
            _ => false,
        }
    }

    /// Lower `receiver?.method(..)` for a receiver that is not a bare local
    /// (`s.match(re)?.join(",")`, `lookup(k)?.at(-1)`) whose type is
    /// `T | undefined` (or `| null`) for a builtin-keyed `T`; see
    /// [`Self::builtin_keyed_receiver_type`].
    ///
    /// JavaScript evaluates the receiver ONCE, and evaluates the call (its
    /// arguments included) only when the receiver is present. The lowering is
    /// exactly that: the receiver is stored in a temporary, and the call is
    /// lowered as the present arm of `temp present ? call : undefined` with
    /// the receiver node answering a read of the temporary narrowed to `T`
    /// (`pinned_nodes`), so every builtin rule sees an ordinary
    /// `T` receiver. Its result is `R | undefined` for the call's `R`. Any
    /// other receiver type is declined with nothing lowered.
    fn optional_builtin_receiver_value_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(call.span.start, call.span.end);
        let node = std::ptr::from_ref(&member.object).addr();
        if self.pinned_nodes.iter().any(|(entry, _, _)| *entry == node) {
            return Ok(None);
        }
        self.speculate(body, |this, body| {
            let block = body.push_block(span);
            let lowered = this.with_stmt_block(
                block,
                |this| -> Result<Option<smelt_hir::ExprId>, SmeltError> {
                    let receiver = this.expression(&member.object, body)?;
                    let receiver_ty = Self::expr_ty(body, receiver);
                    let Some(present_ty) = this.optional_present_type(receiver_ty) else {
                        return Ok(None);
                    };
                    if !this.optional_receiver_rule_applies(present_ty, call) {
                        return Ok(None);
                    }
                    let temp = body.push_local(smelt_hir::LocalDecl {
                        name: Some(this.intern_synthesized_name("smelt_optional_receiver")),
                        ty: receiver_ty,
                        mutable: false,
                        span,
                    });
                    let pat = body.push_pattern(smelt_hir::Pattern::Binding(temp));
                    this.push_stmt_to_sink(
                        body,
                        smelt_hir::Stmt::Let {
                            pat,
                            ty: receiver_ty,
                            value: Some(receiver),
                        },
                    );
                    this.pinned_nodes.push((node, temp, present_ty));
                    let op = this.lower_conditional_arm(body, span, |this, body| {
                        this.call_expression(call, body)
                    });
                    this.pinned_nodes.pop();
                    let op = op?;
                    let temp_read = body.push_expr(Expr {
                        kind: ExprKind::Local(temp),
                        ty: receiver_ty,
                        span,
                    });
                    Ok(Some(this.wrap_optional_receiver_method(
                        temp_read, op, call.span, body,
                    )))
                },
            )?;
            let Some(conditional) = lowered else {
                return Ok(None);
            };
            if let Some(entry) = body.block_at_mut(block) {
                entry.tail = Some(conditional);
            }
            let ty = Self::expr_ty(body, conditional);
            Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Block(block),
                ty,
                span,
            })))
        })
    }

    /// Lower an optional call on an ERASED receiver: `receiver?.m(args)`,
    /// `receiver?.b.m(args)` and `receiver.m?.(args)`. The tested value (the
    /// receiver of the nearest optional link, or the callee member for `?.()`)
    /// decides: when it is `null` or `undefined` the whole call is `undefined`
    /// and its arguments are not evaluated, which is what `?.` means;
    /// otherwise the call runs on the same receiver, evaluated once.
    ///
    /// The member read on an erased receiver answers `undefined` for a nullish
    /// receiver, so without this the call went on to call `undefined` and
    /// threw "value is not a function". The receiver is pinned to a temporary
    /// (see [`Self::optional_builtin_receiver_value_call`]), so the call
    /// re-lowered inside the present arm reads it, not a second evaluation,
    /// and keeps it as the call's receiver.
    pub(in crate::lowering) fn optional_erased_receiver_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // The call's own `?.()` tests the callee member's value; otherwise the
        // nearest optional link of the callee chain tests its receiver, and a
        // nullish one ends the whole chain (`n?.b.map(f)` is `undefined`).
        let tests_callee = call.optional;
        let object = if tests_callee {
            match &call.callee {
                Expression::StaticMemberExpression(member) => &member.object,
                Expression::ComputedMemberExpression(member) => &member.object,
                _ => return Ok(None),
            }
        } else {
            let mut current = &call.callee;
            loop {
                let (object, optional) = match current {
                    Expression::StaticMemberExpression(member) => (&member.object, member.optional),
                    Expression::ComputedMemberExpression(member) => {
                        (&member.object, member.optional)
                    }
                    _ => return Ok(None),
                };
                if optional {
                    break object;
                }
                current = object;
            }
        };
        let span = self.span(call.span.start, call.span.end);
        let node = std::ptr::from_ref(object).addr();
        let call_node = std::ptr::from_ref(call).addr();
        // The call re-lowered inside the present arm must not be claimed again.
        if self.claimed_optional_calls.contains(&call_node)
            || self.pinned_nodes.iter().any(|(entry, _, _)| *entry == node)
        {
            return Ok(None);
        }
        self.speculate(body, |this, body| {
            let block = body.push_block(span);
            let lowered = this.with_stmt_block(
                block,
                |this| -> Result<Option<smelt_hir::ExprId>, SmeltError> {
                    let receiver = this.expression(object, body)?;
                    let receiver_ty = Self::expr_ty(body, receiver);
                    if !matches!(this.ctx.krate.types.get(receiver_ty), Some(Type::Unknown)) {
                        return Ok(None);
                    }
                    // A receiver that is a READ of a binding (possibly through a
                    // narrowing cast) is read again for the test and the call:
                    // that has no effect, and both reads precede the arguments.
                    // Anything else is evaluated once into its own local,
                    // pinned there for the re-lowered call.
                    let reads_binding = match body.expr_at(receiver).map(|expr| &expr.kind) {
                        Some(ExprKind::Local(_)) => true,
                        Some(
                            ExprKind::UnknownCast { value, .. } | ExprKind::TypeAssert { value },
                        ) => matches!(
                            body.expr_at(*value).map(|expr| &expr.kind),
                            Some(ExprKind::Local(_))
                        ),
                        _ => false,
                    };
                    let pinned = if reads_binding {
                        None
                    } else {
                        let temp = body.push_local(smelt_hir::LocalDecl {
                            name: Some(this.intern_synthesized_name("smelt_optional_receiver")),
                            ty: receiver_ty,
                            mutable: false,
                            span,
                        });
                        let pat = body.push_pattern(smelt_hir::Pattern::Binding(temp));
                        this.push_stmt_to_sink(
                            body,
                            smelt_hir::Stmt::Let {
                                pat,
                                ty: receiver_ty,
                                value: Some(receiver),
                            },
                        );
                        this.pinned_nodes.push((node, temp, receiver_ty));
                        Some(temp)
                    };
                    this.claimed_optional_calls.push(call_node);
                    let lowered = Self::optional_erased_call_arms(
                        this,
                        call,
                        object,
                        receiver,
                        reads_binding,
                        pinned,
                        tests_callee,
                        span,
                        body,
                    );
                    this.claimed_optional_calls.pop();
                    if pinned.is_some() {
                        this.pinned_nodes.pop();
                    }
                    let Some((tested, op)) = lowered? else {
                        return Ok(None);
                    };
                    let bool_ty = this.ctx.krate.types.intern(Type::Bool);
                    let mut reads = [Some(tested.first), Some(tested.second)].into_iter();
                    let mut tag_check = |kind| {
                        let read = reads.next().flatten().unwrap_or(tested.first);
                        body.push_expr(Expr {
                            kind: ExprKind::UnknownIs { value: read, kind },
                            ty: bool_ty,
                            span,
                        })
                    };
                    let is_null = tag_check(smelt_hir::UnknownKind::Null);
                    let is_undefined = tag_check(smelt_hir::UnknownKind::Undefined);
                    let nullish = body.push_expr(Expr {
                        kind: ExprKind::BinOp {
                            op: smelt_hir::BinOp::Or,
                            lhs: is_null,
                            rhs: is_undefined,
                        },
                        ty: bool_ty,
                        span,
                    });
                    let op_ty = Self::expr_ty(body, op);
                    // An erased call stays erased: its absent arm is the
                    // `undefined` tag, not an `Option`'s `None` (`null`).
                    let result_ty =
                        if matches!(this.ctx.krate.types.get(op_ty), Some(Type::Unknown)) {
                            op_ty
                        } else {
                            this.optional_chain_result_type(op_ty)
                        };
                    // `?.` answers `undefined`, which an erased result spells
                    // as the `undefined` tag (`Literal::None` would be `null`).
                    let absent =
                        if matches!(this.ctx.krate.types.get(result_ty), Some(Type::Unknown)) {
                            body.push_expr(Expr {
                                kind: ExprKind::Literal(smelt_hir::Literal::Undefined),
                                ty: result_ty,
                                span,
                            })
                        } else {
                            let none_ty = this.ctx.krate.types.intern(Type::UNDEFINED);
                            body.push_expr(Expr {
                                kind: ExprKind::Literal(smelt_hir::Literal::None),
                                ty: none_ty,
                                span,
                            })
                        };
                    Ok(Some(body.push_expr(Expr {
                        kind: ExprKind::Conditional {
                            cond: nullish,
                            then_expr: absent,
                            else_expr: op,
                        },
                        ty: result_ty,
                        span,
                    })))
                },
            )?;
            let Some(conditional) = lowered else {
                return Ok(None);
            };
            if let Some(entry) = body.block_at_mut(block) {
                entry.tail = Some(conditional);
            }
            let ty = Self::expr_ty(body, conditional);
            Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Block(block),
                ty,
                span,
            })))
        })
    }

    /// The two reads of the tested value and the call of an optional erased
    /// call (see [`Self::optional_erased_receiver_call`]); `None` when the
    /// tested value turns out not to be erased.
    ///
    /// The tested value is the receiver, or for `?.()` the callee member read
    /// off it, stored in its own local because reading it again could run an
    /// accessor. A receiver that reads a binding is lowered again for each
    /// read; a pinned one reads its pin.
    #[expect(
        clippy::too_many_arguments,
        reason = "the two arms of one optional call share its lowered receiver, pin and span"
    )]
    fn optional_erased_call_arms(
        this: &mut Self,
        call: &oxc::ast::ast::CallExpression<'_>,
        object: &Expression<'_>,
        receiver: smelt_hir::ExprId,
        reads_binding: bool,
        pinned: Option<smelt_hir::LocalId>,
        tests_callee: bool,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<Option<(TestedReads, smelt_hir::ExprId)>, SmeltError> {
        let receiver_ty = Self::expr_ty(body, receiver);
        let read_receiver =
            |builder: &mut Self, arena: &mut Body| -> Result<smelt_hir::ExprId, SmeltError> {
                match pinned {
                    Some(temp) => Ok(arena.push_expr(Expr {
                        kind: ExprKind::Local(temp),
                        ty: receiver_ty,
                        span,
                    })),
                    None => builder.expression(object, arena),
                }
            };
        // `o.f?.(args)` and `o?.f?.(args)` on an erased `o`: the callee is
        // read ONCE, tested, and called with `o` as its `this`. A member read
        // off a nullish erased value answers `undefined` (it never throws), so
        // the read needs no test of its own: `o?.f?.()` on an absent `o` reads
        // `undefined`, which ends the call as its `?.()` does. Re-lowering the
        // whole call in the present arm would read the member a second time.
        if tests_callee
            && let Expression::StaticMemberExpression(member) = &call.callee
            && !Self::call_has_spread_arguments(call)
        {
            let base = if reads_binding {
                receiver
            } else {
                read_receiver(this, body)?
            };
            let field = this.intern_source_name(member.property.name.as_str());
            let read = body.push_expr(Expr {
                kind: ExprKind::Field {
                    receiver: base,
                    field,
                },
                ty: receiver_ty,
                span,
            });
            let callee_temp = body.push_local(smelt_hir::LocalDecl {
                name: Some(this.intern_synthesized_name("smelt_optional_callee")),
                ty: receiver_ty,
                mutable: false,
                span,
            });
            let callee_pat = body.push_pattern(smelt_hir::Pattern::Binding(callee_temp));
            this.push_stmt_to_sink(
                body,
                smelt_hir::Stmt::Let {
                    pat: callee_pat,
                    ty: receiver_ty,
                    value: Some(read),
                },
            );
            let callee_read = |arena: &mut Body| {
                arena.push_expr(Expr {
                    kind: ExprKind::Local(callee_temp),
                    ty: receiver_ty,
                    span,
                })
            };
            let tested = TestedReads {
                first: callee_read(body),
                second: callee_read(body),
            };
            let op = this.lower_conditional_arm(body, span, |this, body| {
                let callee = callee_read(body);
                let this_value = read_receiver(this, body)?;
                let bound = body.push_expr(Expr {
                    kind: ExprKind::BindThis {
                        callee,
                        receiver: this_value,
                    },
                    ty: receiver_ty,
                    span,
                });
                let args = call
                    .arguments
                    .iter()
                    .map(|arg| this.argument(arg, body))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(body.push_expr(Expr {
                    kind: ExprKind::ClosureCall {
                        callee: bound,
                        args,
                    },
                    ty: receiver_ty,
                    span,
                }))
            })?;
            return Ok(Some((tested, op)));
        }
        let tested = if tests_callee {
            let value = this.expression(&call.callee, body)?;
            let value_ty = Self::expr_ty(body, value);
            if !matches!(this.ctx.krate.types.get(value_ty), Some(Type::Unknown)) {
                return Ok(None);
            }
            let callee_temp = body.push_local(smelt_hir::LocalDecl {
                name: Some(this.intern_synthesized_name("smelt_optional_callee")),
                ty: value_ty,
                mutable: false,
                span,
            });
            let callee_pat = body.push_pattern(smelt_hir::Pattern::Binding(callee_temp));
            this.push_stmt_to_sink(
                body,
                smelt_hir::Stmt::Let {
                    pat: callee_pat,
                    ty: value_ty,
                    value: Some(value),
                },
            );
            let read = |arena: &mut Body| {
                arena.push_expr(Expr {
                    kind: ExprKind::Local(callee_temp),
                    ty: value_ty,
                    span,
                })
            };
            TestedReads {
                first: read(body),
                second: read(body),
            }
        } else if reads_binding {
            let second = read_receiver(this, body)?;
            TestedReads {
                first: receiver,
                second,
            }
        } else {
            TestedReads {
                first: read_receiver(this, body)?,
                second: read_receiver(this, body)?,
            }
        };
        let op =
            this.lower_conditional_arm(body, span, |this, body| this.call_expression(call, body))?;
        Ok(Some((tested, op)))
    }

    /// The present type of a `T | undefined` / `T | null` receiver type: the
    /// inner `T` of an `Optional`, or the one non-nullish arm of a union.
    fn optional_present_type(&self, ty: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
        match self.ctx.krate.types.get(ty)? {
            Type::Optional(inner, _) => Some(*inner),
            Type::Union(items) => {
                let mut present = items
                    .iter()
                    .copied()
                    .filter(|item| !matches!(self.ctx.krate.types.get(*item), Some(Type::None(_))));
                let only = present.next()?;
                (present.next().is_none() && items.len() > 1).then_some(only)
            }
            _ => None,
        }
    }
}

/// The two reads of an optional erased call's tested value (its `null` and
/// `undefined` tag checks), each a distinct expression.
struct TestedReads {
    /// The read the `null` check takes.
    first: smelt_hir::ExprId,
    /// The read the `undefined` check takes.
    second: smelt_hir::ExprId,
}
