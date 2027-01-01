//! Calls through an optional link: `receiver?.m(args)`, `receiver.m?.(args)`
//! and `receiver?.m?.(args)`.
//!
//! JavaScript tests the link once: a nullish receiver (or, for `?.()`, a
//! nullish callee) makes the whole call `undefined` and its arguments are not
//! evaluated; otherwise the call runs on the same receiver. Two families are
//! lowered here:
//!
//! - a receiver whose PRESENT type keys a builtin rule (`string | undefined`,
//!   a record's `Object.prototype` call) or is erased (an optional host object):
//!   the call is lowered once with the
//!   receiver narrowed to that type and wrapped as `present ? call : undefined`;
//! - an ERASED receiver or callee: tag tests on the tested value, the call in
//!   the present arm;
//! - a callee that is a VALUE (`make()?.(x)`, `fns[0]?.(x)`, `(f ?? g)?.(x)`):
//!   it is evaluated once and tested, and the present arm calls it.
//!
//! What follows an optional call in its chain (`f?.(x).length`) runs only where
//! the call did ([`ModuleBuilder::chain_after_optional_call`]).

use crate::SmeltError;
use crate::context::ObjectUse;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::stdlib::present_callee::not_a_function_message;
use oxc::ast::ast::{ChainElement, Expression, ObjectPropertyKind};
use oxc::span::GetSpan;
use smelt_hir::{Body, Expr, ExprKind, Type};
use std::collections::HashMap;

impl ModuleBuilder<'_> {
    /// Lower `local?.method(..)` on an absent-able STRING, ARRAY or erased local.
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
        let call_node = std::ptr::from_ref(call).addr();
        if self.claimed_optional_calls.contains(&call_node) {
            return Ok(None);
        }
        let receiver = self.expression(&member.object, body)?;
        // The member of an undeclared object type is read off the optional
        // itself, so the present arm needs no narrowed copy of the receiver.
        let fact = (!self.undeclared_object_type(inner))
            .then(|| HashMap::from([(name.to_owned(), inner)]));
        self.claimed_optional_calls.push(call_node);
        let lowered = self.with_narrowing(fact, |this| this.answered_call(call, body));
        self.claimed_optional_calls.pop();
        let op = lowered?;
        Ok(Some(self.wrap_optional_receiver_method(
            receiver, op, call.span, body,
        )))
    }

    /// Whether a call through `?.` on a receiver whose present type is `ty`
    /// is lowered by narrowing the receiver to `ty` and wrapping the call
    /// (`optional_builtin_receiver_call`): the builtin method handlers keyed
    /// on `ty` ([`Self::builtin_keyed_receiver_type`]), an erased receiver
    /// (`signal?.addEventListener(..)` on an `AbortSignal | undefined`, whose
    /// member would otherwise be read off the absent value), and a record's
    /// `Object.prototype` call (`maybe?.toString()`, see
    /// `record_object_prototype_call`), which names no own property of the
    /// record and so has no field to read off it.
    fn optional_receiver_rule_applies(
        &mut self,
        ty: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> bool {
        if self.builtin_keyed_receiver_type(ty)
            || self.undeclared_object_type(ty)
            || matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown))
        {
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

    /// Whether `ty` is a named object type this program declares nowhere and no
    /// Rust runtime type backs (`AbortSignal`), so its values are held erased.
    fn undeclared_object_type(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }))
            && !self.declared_class_type(ty)
            && !self.concrete_stdlib_class_type(ty)
            && !self.builtin_keyed_receiver_type(ty)
    }

    /// Whether the builtin method handlers are keyed on a receiver of type
    /// `ty`: a string, a number, an array or tuple, or a regex match value (an array
    /// with extra properties, viewed as one by [`Self::match_array_view`]).
    fn builtin_keyed_receiver_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::String | Type::Float | Type::List(_) | Type::Tuple(_)) => true,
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
        self.unless_absent(
            Tested::Value(&member.object),
            "smelt_optional_receiver",
            call.span,
            body,
            |this, receiver_ty| {
                let present_ty = this
                    .optional_present_type(receiver_ty)
                    .filter(|present_ty| this.optional_receiver_rule_applies(*present_ty, call))?;
                Some(if this.undeclared_object_type(present_ty) {
                    receiver_ty
                } else {
                    present_ty
                })
            },
            |this, body| this.answered_call(call, body),
        )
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
                    let receiver = this.chain_link_value(object, body)?;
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
                    Ok(Some(this.wrap_optional_erased_call(tested, op, span, body)))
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
        // read ONCE, tested, and called with `o` as its `this`. `o?.f?.()` on
        // an absent `o` reads `undefined`, which ends the call as its `?.()`
        // does; `o.f?.()` throws there. Re-lowering the whole call in the
        // present arm would read the member a second time.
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
            let read = if member.optional {
                ExprKind::OptionalField {
                    receiver: base,
                    field,
                }
            } else {
                ExprKind::Field {
                    receiver: base,
                    field,
                }
            };
            let read = body.push_expr(Expr {
                kind: read,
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
            this.lower_conditional_arm(body, span, |this, body| this.answered_call(call, body))?;
        Ok(Some((tested, op)))
    }

    /// `op`, the call of an optional erased link, where the tested value is
    /// neither `null` nor `undefined`; `undefined` otherwise.
    fn wrap_optional_erased_call(
        &mut self,
        tested: TestedReads,
        op: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let mut tag_check = |value, kind| {
            body.push_expr(Expr {
                kind: ExprKind::UnknownIs { value, kind },
                ty: bool_ty,
                span,
            })
        };
        let is_null = tag_check(tested.first, smelt_hir::UnknownKind::Null);
        let is_undefined = tag_check(tested.second, smelt_hir::UnknownKind::Undefined);
        let nullish = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: smelt_hir::BinOp::Or,
                lhs: is_null,
                rhs: is_undefined,
            },
            ty: bool_ty,
            span,
        });
        let (then_expr, result_ty) = self.absent_arm(Self::expr_ty(body, op), span, body);
        body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond: nullish,
                then_expr,
                else_expr: op,
            },
            ty: result_ty,
            span,
        })
    }

    /// The `undefined` an optional chain answers where its link is absent, and
    /// the type of the whole chain, given `op_ty`, the type it has otherwise.
    ///
    /// An erased result stays erased: its absent arm is the `undefined` tag, not
    /// an `Option`'s `None`.
    fn absent_arm(
        &mut self,
        op_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> (smelt_hir::ExprId, smelt_hir::TypeId) {
        let erased = matches!(self.ctx.krate.types.get(op_ty), Some(Type::Unknown));
        let (ty, result_ty) = if erased {
            (op_ty, op_ty)
        } else {
            let undefined_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
            (undefined_ty, self.optional_chain_result_type(op_ty))
        };
        let kind = ExprKind::Literal(smelt_hir::Literal::Undefined);
        (body.push_expr(Expr { kind, ty, span }), result_ty)
    }

    /// Lower `callee?.(args)` for a callee that is a value rather than a name
    /// or a named member: a call result, an element, a conditional, a logical
    /// or an asserted expression.
    ///
    /// The callee is evaluated once into a local. Where it is neither `null`
    /// nor `undefined`, the call is lowered as `callee(args)` is, with the
    /// callee node answering a read of that local (`pinned_nodes`), so each
    /// callee form keeps its own argument rules. A callee whose type has no
    /// absent value is declined with nothing lowered.
    pub(in crate::lowering) fn optional_value_callee_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // `o?.m?.()` on a typed `o` with an erased `m`: the call ends for an
        // absent `o` too, which a named member of a present one does not ask.
        let erased_member = match peel(&call.callee, Wrappers::Parens) {
            Expression::StaticMemberExpression(member) if member.optional => true,
            Expression::Identifier(_)
            | Expression::StaticMemberExpression(_)
            | Expression::PrivateFieldExpression(_) => return Ok(None),
            _ => false,
        };
        if !call.optional {
            return Ok(None);
        }
        self.unless_absent(
            Tested::Callee(&call.callee),
            "smelt_optional_callee",
            call.span,
            body,
            |this, callee_ty| {
                let present = this.present_or_erased_type(callee_ty)?;
                let erased = matches!(this.ctx.krate.types.get(present), Some(Type::Unknown));
                (erased || !erased_member).then_some(present)
            },
            |this, body| this.answered_call(call, body),
        )
    }

    /// Lower the chain `expression` where an optional call is followed by
    /// further links (`f?.(x).length`, `o?.m(x).trim()`): those links run only
    /// where the call did, since `?.` ends the whole chain. `None` when no such
    /// call is below `expression`.
    pub(in crate::lowering) fn chain_after_optional_call(
        &mut self,
        expression: &ChainElement<'_>,
        body: &mut Body,
        rest: &mut dyn FnMut(&mut Self, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let below = match expression {
            ChainElement::CallExpression(call) => Some(&call.callee),
            ChainElement::StaticMemberExpression(member) => Some(&member.object),
            ChainElement::ComputedMemberExpression(member) => Some(&member.object),
            ChainElement::PrivateFieldExpression(member) => Some(&member.object),
            ChainElement::TSNonNullExpression(non_null) => Some(&non_null.expression),
        };
        self.after_optional_call(below, expression.span(), body, rest)
    }

    /// Lower `rest`, the links after the last optional call of the chain ending
    /// at `below`, where that call ran ([`Self::chain_after_optional_call`]).
    ///
    /// A typed call is tested by its value: TypeScript refuses the next link on
    /// a call that may itself answer an absent value, so an absent one is the
    /// `?.`. An erased call may answer `undefined` from a present callee, where
    /// the next link throws: there the value its `?.` tests decides.
    fn after_optional_call(
        &mut self,
        below: Option<&Expression<'_>>,
        source_span: oxc::span::Span,
        body: &mut Body,
        rest: &mut dyn FnMut(&mut Self, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some((link, tested)) = below.and_then(|below| self.optional_call_link(below)) else {
            return Ok(None);
        };
        if let Some(lowered) = self.unless_absent(
            Tested::Value(link),
            "smelt_optional_link",
            source_span,
            body,
            |this, link_ty| this.optional_present_type(link_ty),
            &mut *rest,
        )? {
            return Ok(Some(lowered));
        }
        self.unless_absent(
            tested,
            "smelt_optional_callee",
            source_span,
            body,
            |this, tested_ty| this.present_or_erased_type(tested_ty),
            rest,
        )
    }

    /// Lower `rest`, the chain `expression`, whose plain links after a `?.`
    /// run only where that `?.` did not end it.
    pub(in crate::lowering) fn chain_after_optional_member(
        &mut self,
        expression: &ChainElement<'_>,
        body: &mut Body,
        rest: &mut dyn FnMut(&mut Self, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let (below, optional) = match expression {
            ChainElement::CallExpression(call) => (&call.callee, call.optional),
            ChainElement::StaticMemberExpression(member) => (&member.object, member.optional),
            ChainElement::ComputedMemberExpression(member) => (&member.object, member.optional),
            ChainElement::PrivateFieldExpression(member) => (&member.object, member.optional),
            ChainElement::TSNonNullExpression(non_null) => (&non_null.expression, true),
        };
        let tested = self.continued_member_object(below, optional);
        // `o?.m(x)` tests an erased `o` itself
        // ([`Self::optional_erased_receiver_call`]).
        let tests_itself = matches!((expression, tested), (ChainElement::CallExpression(call), Some(object))
            if member_receiver(&call.callee).is_some_and(|receiver| std::ptr::eq(receiver, object)));
        let runs_code = match expression {
            ChainElement::CallExpression(call) => Self::arguments_run_code(call),
            ChainElement::ComputedMemberExpression(member) => {
                !Self::is_effect_free_operand(&member.expression)
            }
            ChainElement::StaticMemberExpression(_)
            | ChainElement::PrivateFieldExpression(_)
            | ChainElement::TSNonNullExpression(_) => false,
        };
        let guarded = runs_code || Self::links_run_code(below, tested);
        self.after_optional_member(
            (tested, guarded),
            tests_itself,
            expression.span(),
            body,
            rest,
        )
    }

    /// Lower `rest`, the links after the member read `tested?.member`.
    ///
    /// Where each link carries the absence of the one before it in its `Option`,
    /// the links are lowered in place. Three chains lose it: one whose value has
    /// no absence (`o?.text.length` is a count), one with a plain link on an
    /// erased value, whose `undefined` the link throws on but a chain that
    /// ended answers, and one with a link that takes no `Option`
    /// (`pair?.[1](4)`). A fourth may not run its links at all: one of them runs
    /// code of its own (`guarded`), as `o?.a.at(next())` does. Such a chain is
    /// lowered again, with `tested` evaluated
    /// first and the links run only where it is present.
    fn after_optional_member(
        &mut self,
        (tested, guarded): (Option<&Expression<'_>>, bool),
        tests_itself: bool,
        source_span: oxc::span::Span,
        body: &mut Body,
        rest: &mut dyn FnMut(&mut Self, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(tested) = tested else {
            return rest(self, body);
        };
        let before = self.erased_chain_receivers;
        let span = self.span(source_span.start, source_span.end);
        let in_place = self.speculate_statements(span, body, |this, arena| {
            // A link may refuse the `Option` (`pair?.[1](4)` calls no
            // optional): where the value is present it does not.
            let Ok(lowered) = rest(this, arena) else {
                return Ok(None);
            };
            let absence_kept = !guarded
                && this.erased_chain_receivers == before
                && matches!(
                    this.ctx.krate.types.get(Self::expr_ty(arena, lowered)),
                    Some(Type::Optional(..))
                );
            Ok(absence_kept.then_some(lowered))
        })?;
        if let Some(lowered) = in_place {
            return Ok(lowered);
        }
        let lowered = self.unless_absent(
            Tested::Value(tested),
            "smelt_optional_link",
            source_span,
            body,
            |this, tested_ty| {
                let present = this.present_or_erased_type(tested_ty)?;
                let erased = matches!(this.ctx.krate.types.get(present), Some(Type::Unknown));
                (!erased || !tests_itself).then_some(present)
            },
            &mut *rest,
        )?;
        lowered.map_or_else(|| rest(self, body), Ok)
    }

    /// Lower `op` where `link`, the object of the last link of an optional chain,
    /// is present: its value is evaluated once, and `op` reads it. `None`, with
    /// nothing lowered, for a link that is never absent.
    pub(in crate::lowering) fn where_link_present(
        &mut self,
        link: &Expression<'_>,
        source_span: oxc::span::Span,
        body: &mut Body,
        op: impl FnOnce(&mut Self, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        self.unless_absent(
            Tested::Value(link),
            "smelt_optional_link",
            source_span,
            body,
            |this, link_ty| this.present_or_erased_type(link_ty),
            op,
        )
    }

    /// The value whose absence ends the chain of `member` before its key.
    pub(in crate::lowering) fn value_tested_before_key<'a, 'b>(
        &self,
        member: &'a oxc::ast::ast::ComputedMemberExpression<'b>,
    ) -> Option<&'a Expression<'b>> {
        if member.optional {
            return Some(&member.object);
        }
        self.continued_member_object(&member.object, false)
    }

    /// `callee`, the lowering of `call`'s callee, where the last `?.` before the
    /// call found its object present: an absent callee is then a missing function
    /// (`by?.[key](x)` without that key), whose call throws, and not a chain that
    /// ended.
    pub(in crate::lowering) fn present_in_tested_chain(
        &self,
        callee: smelt_hir::ExprId,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let found = self
            .continued_member_object(&call.callee, call.optional)
            .and_then(|object| self.pinned_temp(object))
            .is_some_and(|(temp, present_ty)| Self::local_ty(body, temp) != present_ty);
        if !found {
            return callee;
        }
        let message = not_a_function_message(&call.callee, &self.source);
        self.checked_present(callee, &ObjectUse::Other(message), body)
    }

    /// Record that a plain link reads a member off the erased value of
    /// `object`, when `object` is the earlier part of an optional chain.
    pub(in crate::lowering) fn note_erased_chain_receiver(&mut self, object: &Expression<'_>) {
        if self.continued_member_object(object, false).is_some() {
            self.erased_chain_receivers += 1;
        }
    }

    /// Whether a link of the chain ending at `last`, above the value `tested`,
    /// runs code besides its own read or call: in a key or an argument.
    fn links_run_code(last: &Expression<'_>, tested: Option<&Expression<'_>>) -> bool {
        let mut link = Some(last);
        while let Some(at) = link
            && tested.is_some_and(|value| !std::ptr::eq(at, value))
        {
            let runs_code = match at {
                Expression::CallExpression(call) => Self::arguments_run_code(call),
                Expression::ComputedMemberExpression(member) => {
                    !Self::is_effect_free_operand(&member.expression)
                }
                _ => false,
            };
            if runs_code {
                return true;
            }
            link = link_below(at);
        }
        false
    }

    /// Whether evaluating an argument of `call` runs source code.
    fn arguments_run_code(call: &oxc::ast::ast::CallExpression<'_>) -> bool {
        call.arguments
            .iter()
            .any(|argument| argument.as_expression().is_none_or(Self::value_runs_code))
    }

    /// Whether evaluating `value` runs source code.
    ///
    /// A function is a value: its body runs only when something calls it. An
    /// object or list literal is one too, and runs what its parts run. A spread
    /// part iterates or reads getters, and a computed key may be converted to a
    /// string, so either counts as code.
    fn value_runs_code(value: &Expression<'_>) -> bool {
        match value {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => false,
            Expression::ObjectExpression(object) => {
                object.properties.iter().any(|property| match property {
                    ObjectPropertyKind::ObjectProperty(field) => {
                        field.computed || Self::value_runs_code(&field.value)
                    }
                    ObjectPropertyKind::SpreadProperty(_) => true,
                })
            }
            Expression::ArrayExpression(list) => list.elements.iter().any(|element| {
                !element.is_elision() && element.as_expression().is_none_or(Self::value_runs_code)
            }),
            other => !Self::is_effect_free_operand(other),
        }
    }

    /// The value of `link`, which an earlier optional call of its chain ends too.
    fn chain_link_value(
        &mut self,
        link: &Expression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let tested = link_below(link)
            .and_then(|below| self.continued_member_object(below, link_is_optional(link)));
        let mut read = |this: &mut Self, arena: &mut Body| this.expression(link, arena);
        let mut rest = |this: &mut Self, arena: &mut Body| {
            let guarded = Self::links_run_code(link, tested);
            this.after_optional_member((tested, guarded), false, link.span(), arena, &mut read)
        };
        let earlier = self.after_optional_call(link_below(link), link.span(), body, &mut rest)?;
        earlier.map_or_else(|| rest(self, body), Ok)
    }

    /// Lower `op` where the value of `tested` is neither `null` nor
    /// `undefined`, and `undefined` where it is.
    ///
    /// JavaScript evaluates the tested value ONCE, and what follows it only
    /// when it is present. The lowering is exactly that: the value is stored in
    /// a local named after `name`, and while `op` is lowered the node `tested`
    /// answers a read of that local at the type `present` gives for the value's
    /// type (`pinned_nodes`). `None`, with nothing lowered, when `present`
    /// declines that type or `tested` is pinned already.
    fn unless_absent(
        &mut self,
        tested: Tested<'_, '_>,
        name: &str,
        source_span: oxc::span::Span,
        body: &mut Body,
        present: impl FnOnce(&mut Self, smelt_hir::TypeId) -> Option<smelt_hir::TypeId>,
        op: impl FnOnce(&mut Self, &mut Body) -> Result<smelt_hir::ExprId, SmeltError>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.pinned_temp(tested.expression()).is_some() {
            return Ok(None);
        }
        let span = self.span(source_span.start, source_span.end);
        self.speculate(body, |this, body| {
            let block = body.push_block(span);
            let lowered = this.with_stmt_block(
                block,
                |this| -> Result<Option<smelt_hir::ExprId>, SmeltError> {
                    let pinned = this.pinned_nodes.len();
                    if let Tested::Callee(callee) = tested {
                        this.pin_member_receiver(callee, span, body)?;
                    }
                    let tested = tested.expression();
                    let value = this.chain_link_value(tested, body)?;
                    let value_ty = Self::expr_ty(body, value);
                    let Some(present_ty) = present(this, value_ty) else {
                        this.pinned_nodes.truncate(pinned);
                        return Ok(None);
                    };
                    // An `unknown | undefined` value holds its absence as the
                    // `Option`'s or as a tag; erased, it is always a tag.
                    let held = body.written_cast(value);
                    let erased = held.is_some()
                        || matches!(this.ctx.krate.types.get(present_ty), Some(Type::Unknown));
                    let (value, value_ty) = if let Some(held) = held {
                        (held, Self::expr_ty(body, held))
                    } else if erased && value_ty != present_ty {
                        let kind = ExprKind::TypeAssert { value };
                        let ty = present_ty;
                        (body.push_expr(Expr { kind, ty, span }), ty)
                    } else {
                        (value, value_ty)
                    };
                    let temp = this.stored_in_local(name, value, span, body);
                    this.pinned_nodes
                        .push((std::ptr::from_ref(tested).addr(), temp, present_ty));
                    let arm = this.lower_conditional_arm(body, span, op);
                    this.pinned_nodes.truncate(pinned);
                    let arm = arm?;
                    let read = |arena: &mut Body| {
                        arena.push_expr(Expr {
                            kind: ExprKind::Local(temp),
                            ty: value_ty,
                            span,
                        })
                    };
                    let first = read(body);
                    if !erased {
                        let absent = this.absent_arm(Self::expr_ty(body, arm), span, body);
                        return Ok(Some(this.where_present(
                            first,
                            arm,
                            absent,
                            source_span,
                            body,
                        )));
                    }
                    let second = read(body);
                    let reads = TestedReads { first, second };
                    Ok(Some(this.wrap_optional_erased_call(reads, arm, span, body)))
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

    /// Store the receiver of the member `tested` in a local of its own, and pin
    /// it there: a call through the tested member names its receiver again, and
    /// evaluating it again could run code. A receiver that is a binding is
    /// read again instead, which has no effect.
    fn pin_member_receiver(
        &mut self,
        tested: &Expression<'_>,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let Some(object) = member_receiver(tested) else {
            return Ok(());
        };
        if self.pinned_temp(object).is_some()
            || matches!(
                peel(object, Wrappers::Transparent),
                Expression::Identifier(_) | Expression::ThisExpression(_) | Expression::Super(_)
            )
        {
            return Ok(());
        }
        let value = self.chain_link_value(object, body)?;
        let ty = Self::expr_ty(body, value);
        let temp = self.stored_in_local("smelt_optional_receiver", value, span, body);
        self.pinned_nodes
            .push((std::ptr::from_ref(object).addr(), temp, ty));
        Ok(())
    }

    /// Store `value` in a new local named after `name`, in the current
    /// statement block.
    pub(in crate::lowering) fn stored_in_local(
        &mut self,
        name: &str,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::LocalId {
        let ty = Self::expr_ty(body, value);
        let temp = body.push_local(smelt_hir::LocalDecl {
            name: Some(self.intern_synthesized_name(name)),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(smelt_hir::Pattern::Binding(temp));
        self.push_stmt_to_sink(
            body,
            smelt_hir::Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        temp
    }

    /// Call the member callee of `call` through the local it is pinned to:
    /// an erased function with the member's object as its `this`. `None` when the
    /// callee is not a pinned member.
    pub(in crate::lowering) fn pinned_member_callee_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(object) = member_receiver(&call.callee) else {
            return Ok(None);
        };
        let Some(callee) = self.pinned_read(&call.callee, body) else {
            return Ok(None);
        };
        let callee_span = call.callee.span();
        let callee_ty = Self::expr_ty(body, callee);
        if !matches!(self.ctx.krate.types.get(callee_ty), Some(Type::Unknown)) {
            return self
                .member_value_call(callee, callee_span, call, body)
                .map(Some);
        }
        let receiver = self.expression(object, body)?;
        let bound = body.push_expr(Expr {
            kind: ExprKind::BindThis { callee, receiver },
            ty: callee_ty,
            span: self.span(callee_span.start, callee_span.end),
        });
        self.erased_value_call(bound, callee_span, call, body)
            .map(Some)
    }

    /// [`Self::optional_present_type`], or `ty` itself when it is erased: such a
    /// value is tested by its tag.
    fn present_or_erased_type(&self, ty: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown) => Some(ty),
            _ => self.optional_present_type(ty),
        }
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
#[derive(Clone, Copy)]
struct TestedReads {
    /// The read the `null` check takes.
    first: smelt_hir::ExprId,
    /// The read the `undefined` check takes.
    second: smelt_hir::ExprId,
}

/// The value a `?.` tests.
#[derive(Clone, Copy)]
enum Tested<'a, 'b> {
    /// The callee of `callee?.()`, which is called afterwards: the receiver of a
    /// member callee is its `this`.
    Callee(&'a Expression<'b>),
    /// Any other value.
    Value(&'a Expression<'b>),
}

impl<'a, 'b> Tested<'a, 'b> {
    /// The expression that yields the value.
    const fn expression(self) -> &'a Expression<'b> {
        match self {
            Self::Callee(expression) | Self::Value(expression) => expression,
        }
    }
}

/// The object of a member read (`o` of `o.m`, `o[k]` and `(o.m)`).
fn member_receiver<'a>(expression: &'a Expression<'a>) -> Option<&'a Expression<'a>> {
    match peel(expression, Wrappers::Parens) {
        Expression::StaticMemberExpression(member) => Some(&member.object),
        Expression::ComputedMemberExpression(member) => Some(&member.object),
        _ => None,
    }
}

/// The links of an optional chain still to evaluate. A link whose value is
/// already in a local (`pinned_nodes`) ends the walk: it and everything below
/// it ran, and was present, before the links above it are lowered.
impl ModuleBuilder<'_> {
    /// The last optional call of the chain ending at `expression`, and the value
    /// its `?.` tests: `f?.(x)` and `f`, or `o?.m(x)` and `o`.
    fn optional_call_link<'a, 'b>(
        &self,
        expression: &'a Expression<'b>,
    ) -> Option<(&'a Expression<'b>, Tested<'a, 'b>)> {
        let mut link = expression;
        loop {
            if self.pinned_temp(link).is_some() {
                return None;
            }
            if let Expression::CallExpression(call) = link {
                if call.optional {
                    return Some((link, Tested::Callee(&call.callee)));
                }
                if link_is_optional(&call.callee) {
                    return link_below(&call.callee).map(|object| (link, Tested::Value(object)));
                }
            }
            link = link_below(link)?;
        }
    }

    /// The value the last `?.` member read of a chain tests, when a plain link
    /// follows it: `o` in `o?.a.b`. The chain is a link applied to `below`,
    /// itself written with `?.` when `optional`.
    fn continued_member_object<'a, 'b>(
        &self,
        below: &'a Expression<'b>,
        optional: bool,
    ) -> Option<&'a Expression<'b>> {
        let mut continued = !optional;
        let mut link = below;
        loop {
            if self.pinned_temp(link).is_some() {
                return None;
            }
            let object = link_below(link)?;
            if !link_is_optional(link) {
                continued |= !matches!(link, Expression::TSNonNullExpression(_));
            } else if continued && !matches!(link, Expression::CallExpression(_)) {
                return Some(object);
            }
            link = object;
        }
    }
}

/// Whether the chain link `expression` is written with `?.`.
fn link_is_optional(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::CallExpression(call) => call.optional,
        Expression::StaticMemberExpression(member) => member.optional,
        Expression::ComputedMemberExpression(member) => member.optional,
        Expression::PrivateFieldExpression(member) => member.optional,
        _ => false,
    }
}

/// The expression the chain link `expression` is applied to.
fn link_below<'a, 'b>(expression: &'a Expression<'b>) -> Option<&'a Expression<'b>> {
    match expression {
        Expression::CallExpression(call) => Some(&call.callee),
        Expression::StaticMemberExpression(member) => Some(&member.object),
        Expression::ComputedMemberExpression(member) => Some(&member.object),
        Expression::PrivateFieldExpression(member) => Some(&member.object),
        Expression::TSNonNullExpression(non_null) => Some(&non_null.expression),
        _ => None,
    }
}
