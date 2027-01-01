//! Assignments: targets, global writes, updates, logical assignment, properties
//! assigned onto callable locals, and what an assignment does to narrowing.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::checker_types::MemberRead;
use crate::lowering::compound_operators::PlaceOperator;
use crate::lowering::private_in::PrivateUse;
use crate::lowering::specialization::StaticWriteTarget;
use crate::lowering::stmt::destructured_pattern::DestructuringPattern;
use oxc::ast::ast::{AssignmentTarget, Expression, SimpleAssignmentTarget};
use oxc::span::GetSpan;
use oxc::syntax::operator::{AssignmentOperator, UpdateOperator};
use smelt_hir::{
    BinOp, Body, ErasureReason, Expr, ExprKind, Literal, LocalDecl, Pattern, Span, Stmt, Type,
};

impl ModuleBuilder<'_> {
    /// Return the mutable-global item id an assignment target names, if any.
    ///
    /// A function-local or test-body binding with the same name shadows the
    /// module global, so a registered local always wins over the global path.
    fn assignment_target_mutable_global(
        &self,
        target: &AssignmentTarget<'_>,
    ) -> Option<StaticWriteTarget> {
        if let AssignmentTarget::StaticMemberExpression(member) = target {
            return self.static_field_write_storage(member);
        }
        if let AssignmentTarget::PrivateFieldExpression(member) = target {
            return self
                .static_member_write_target(&member.object, &format!("#{}", member.field.name));
        }
        let AssignmentTarget::AssignmentTargetIdentifier(identifier) = target else {
            return None;
        };
        if self.scope.is_bound(identifier.name.as_str()) {
            return None;
        }
        self.mutable_global_target(identifier.name.as_str())
    }

    /// The store of `value` into `target`, evaluating to the stored value: a
    /// `GlobalSet`, or a call of an inherited static's setter (which returns
    /// what it stored).
    fn static_target_store(
        &mut self,
        target: StaticWriteTarget,
        value: smelt_hir::ExprId,
        ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        Ok(match target {
            StaticWriteTarget::Global { item, .. } => body.push_expr(Expr {
                kind: ExprKind::GlobalSet { item, value },
                ty,
                span,
            }),
            StaticWriteTarget::Receiver {
                class,
                field,
                ty: static_ty,
            } => Self::static_dispatch_expr(
                class,
                smelt_hir::StaticMember::Set(field),
                vec![value],
                static_ty,
                span,
                body,
            ),
            // The setter returns nothing: a static accessor write used as a
            // value (`a = (C.x = v)`) reads `undefined`.
            StaticWriteTarget::Accessor { setter, .. } => {
                let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                self.static_accessor_call(setter, vec![value], none_ty, span, body)?
            }
            StaticWriteTarget::Inherited {
                access,
                ty: static_ty,
            } => {
                let callee = body.push_expr(Expr {
                    kind: ExprKind::Item(access.setter, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                    ty: self.item_expr_type(access.setter, span)?,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::Call {
                        callee,
                        args: vec![value],
                    },
                    ty: static_ty,
                    span,
                })
            }
        })
    }

    /// The current value of `target` and its type: a `GlobalGet`, or a call
    /// of an inherited static's getter.
    fn static_target_load(
        &mut self,
        target: StaticWriteTarget,
        span: Span,
        body: &mut Body,
    ) -> Result<(smelt_hir::ExprId, smelt_hir::TypeId), SmeltError> {
        Ok(match target {
            StaticWriteTarget::Global { item, ty } => {
                (self.module_global_read(item, ty, span, body), ty)
            }
            StaticWriteTarget::Receiver { class, field, ty } => (
                Self::static_dispatch_expr(
                    class,
                    smelt_hir::StaticMember::Get(field),
                    Vec::new(),
                    ty,
                    span,
                    body,
                ),
                ty,
            ),
            StaticWriteTarget::Accessor { getter, ty, .. } => {
                let Some(getter) = getter else {
                    return Err(SmeltError::unsupported(
                        span,
                        "a static accessor without a getter is read here",
                    ));
                };
                (
                    self.static_accessor_call(getter, Vec::new(), ty, span, body)?,
                    ty,
                )
            }
            StaticWriteTarget::Inherited { access, ty } => {
                let callee = body.push_expr(Expr {
                    kind: ExprKind::Item(access.getter, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                    ty: self.item_expr_type(access.getter, span)?,
                    span,
                });
                (
                    body.push_expr(Expr {
                        kind: ExprKind::Call {
                            callee,
                            args: Vec::new(),
                        },
                        ty,
                        span,
                    }),
                    ty,
                )
            }
        })
    }

    /// Desugar an assignment to a lifted mutable global into a `GlobalSet`.
    ///
    /// Reuses [`Self::assignment_parts`] to compute the stored value (which
    /// reads the current value through `GlobalGet` for compound and logical
    /// operators), then wraps it in a `GlobalSet` that evaluates to the stored
    /// value so `x = e` / `x += e` compose as expressions. Returns `Ok(None)`
    /// when the target is not a lifted global so ordinary lowering proceeds.
    pub(in crate::lowering) fn try_global_assignment_expression(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // `globalThis.<Name> = ...` for a reassigned modeled host constructor
        // desugars to a `HostGlobalWrite` slot store; it must intercept before
        // the lifted-mutable-global path and the ordinary member-assignment path.
        if let Some(write) = self.try_host_global_write_expression(assign, body)? {
            return Ok(Some(write));
        }
        // `res.statusCode = 200` is a status-line WRITE on a modeled receiver,
        // not a field store, so it intercepts here alongside the other
        // desugared member assignments.
        if let Some(write) = self.try_server_response_assignment_expression(assign, body)? {
            return Ok(Some(write));
        }
        // `url.pathname = '/x'` is a component WRITE on a modeled receiver, for
        // the same reason.
        if let Some(write) = self.try_url_assignment_expression(assign, body)? {
            return Ok(Some(write));
        }
        if let AssignmentTarget::PrivateFieldExpression(member) = &assign.left {
            let private_use = PrivateUse::of_assignment(assign.operator);
            let stored = self.on_private_class(
                &member.object,
                (member.field.name.as_str(), private_use),
                body,
                |this, tested| this.try_global_assignment_expression(assign, tested),
            )?;
            if stored.is_some() {
                return Ok(stored);
            }
        }
        let Some(target) = self.assignment_target_mutable_global(&assign.left) else {
            return Ok(None);
        };
        let (_target, value) = self.assignment_parts(assign, body)?;
        let ty = Self::expr_ty(body, value);
        let span = self.span(assign.span.start, assign.span.end);
        self.static_target_store(target, value, ty, span, body)
            .map(Some)
    }

    /// The static or module variable `target` that `update` counts, at the type
    /// the tests around it leave.
    fn updated_static_operand(
        &mut self,
        update: &oxc::ast::ast::UpdateExpression<'_>,
        target: StaticWriteTarget,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(update.span.start, update.span.end);
        let (current, _) = self.static_target_load(target, span, body)?;
        Ok(self.narrowed_update_operand(update, current, body))
    }

    /// Desugar an increment/decrement of a lifted mutable global.
    ///
    /// Prefix `++x` evaluates to the stored (new) value, so the `GlobalSet`
    /// itself is returned. Postfix `x++` must evaluate to the old value while
    /// still storing the incremented one; when `keep_old_value` is set (an
    /// expression-value position) the old value is captured in a temporary
    /// before the store, both evaluated between the operands around them
    /// ([`Self::evaluated_in_place`]). In statement/loop
    /// positions the result is discarded, so the `GlobalSet` is returned
    /// directly. Returns `Ok(None)` when the target is not a lifted global.
    pub(in crate::lowering) fn try_global_update_expression(
        &mut self,
        update: &oxc::ast::ast::UpdateExpression<'_>,
        body: &mut Body,
        keep_old_value: bool,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // `Class.count++` on a mutable static updates its live storage.
        let target = match &update.argument {
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                let Some(target) = self.static_field_write_storage(member) else {
                    return Ok(None);
                };
                target
            }
            SimpleAssignmentTarget::PrivateFieldExpression(member) => {
                let counted = self.on_private_class(
                    &member.object,
                    (member.field.name.as_str(), PrivateUse::Read),
                    body,
                    |this, tested| {
                        this.try_global_update_expression(update, tested, keep_old_value)
                    },
                )?;
                if counted.is_some() {
                    return Ok(counted);
                }
                let Some(target) = self
                    .static_member_write_target(&member.object, &format!("#{}", member.field.name))
                else {
                    return Ok(None);
                };
                target
            }
            SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                // A same-named local (function body or re-lowered test setup)
                // shadows the module global; the ordinary local update path
                // handles it.
                if self.scope.is_bound(identifier.name.as_str()) {
                    return Ok(None);
                }
                let Some(target) = self.mutable_global_target(identifier.name.as_str()) else {
                    return Ok(None);
                };
                target
            }
            _ => return Ok(None),
        };
        let span = self.span(update.span.start, update.span.end);
        let op = match update.operator {
            UpdateOperator::Increment => BinOp::Add,
            UpdateOperator::Decrement => BinOp::Sub,
        };
        let build_set =
            |this: &mut Self, target_body: &mut Body| -> Result<smelt_hir::ExprId, SmeltError> {
                let current = this.updated_static_operand(update, target, target_body)?;
                let next = this.stepped_value(op, current, update.span, target_body);
                let ty = Self::expr_ty(target_body, next);
                this.static_target_store(target, next, ty, span, target_body)
            };
        if update.prefix || !keep_old_value {
            let set = build_set(self, body)?;
            return Ok(Some(set));
        }
        // Postfix in an expression-value position: capture the old value in a
        // temporary, store, then evaluate to the captured old value.
        let current = self.updated_static_operand(update, target, body)?;
        let old = self.counted_value(current, update.span, body);
        let ty = Self::expr_ty(body, old);
        let temp_local = body.push_local(LocalDecl {
            name: Some(
                self.ctx
                    .krate
                    .symbols
                    .intern_synthesized(&smelt_hir::SynthesizedName::new("__smelt_global_old")),
            ),
            ty,
            mutable: false,
            span,
        });
        let temp_pat = body.push_pattern(Pattern::Binding(temp_local));
        let set = build_set(self, body)?;
        let answer = body.push_expr(Expr {
            kind: ExprKind::Local(temp_local),
            ty,
            span,
        });
        let hold = Stmt::Let {
            pat: temp_pat,
            ty,
            value: Some(old),
        };
        Ok(Some(self.evaluated_in_place(
            body,
            span,
            [hold, Stmt::Expr(set)],
            answer,
        )))
    }

    /// Extract target and value from assignment expression.
    pub(in crate::lowering) fn assignment_parts(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
    ) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let private_use = PrivateUse::of_assignment(assign.operator);
        let target = self.assignment_target_expr(&assign.left, private_use, body)?;
        let target = if assign.operator == AssignmentOperator::Assign {
            Self::as_declared(target, body)
        } else {
            target
        };
        let value = self.assignment_value(assign, target, body)?;
        Ok((target, value))
    }

    /// `target` at the type its variable is declared with, when it is one: what a test
    /// found it to hold says nothing about the value it can take.
    fn as_declared(target: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let mut place = target;
        while let Some(&ExprKind::TypeAssert { value } | &ExprKind::UnknownCast { value, .. }) =
            body.expr_at(place).map(|expr| &expr.kind)
        {
            place = value;
        }
        let Some(&ExprKind::Local(local)) = body.expr_at(place).map(|expr| &expr.kind) else {
            return target;
        };
        let ty = Self::local_ty(body, local);
        if Self::expr_ty(body, target) == ty {
            return target;
        }
        let span = Self::body_expr_span(body, target);
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }

    /// Lower the value an assignment stores, given its already-lowered target.
    ///
    /// `target` is the READ of the assigned place: a compound operator
    /// (`x op= y`) combines it with the right-hand side, and a plain `=` only
    /// uses its type as the right-hand side's hint. Split from
    /// [`Self::assignment_parts`] so a desugared member write whose read is an
    /// operation rather than a place (`url.pathname += '/'`) shares every
    /// operator's semantics with the ordinary path.
    pub(in crate::lowering) fn assignment_value(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        target: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let target_ty = Self::expr_ty(body, target);
        // A local narrowed to `null` (`if (!xs) { xs = []; .. }`) is a fact
        // about what it holds now, not about what it may hold: the stored
        // value is hinted by the local's declared storage. Hinting `[]` with
        // the narrowed `None` typed the empty list as `()`.
        let store_ty = match (
            body.expr_at(target).map(|expr| &expr.kind),
            self.ctx.krate.types.get(target_ty),
        ) {
            (Some(ExprKind::Local(local)), Some(Type::None(_))) => Self::local_ty(body, *local),
            _ => target_ty,
        };
        let right_ty_hint = match assign.operator {
            AssignmentOperator::Assign => Some(store_ty),
            AssignmentOperator::LogicalNullish => self.non_nullish_type(target_ty),
            AssignmentOperator::LogicalOr | AssignmentOperator::LogicalAnd => Some(target_ty),
            _ => None,
        };
        let right = self.expression_with_hint(&assign.right, body, right_ty_hint)?;
        let value = match assign.operator {
            AssignmentOperator::Assign => {
                // What the local holds now says nothing about the value it can
                // take: `p = stack.pop()!` in `while (p)`.
                let slot = match body.expr_at(target).map(|expr| &expr.kind) {
                    Some(ExprKind::Local(local)) => Self::local_ty(body, *local),
                    _ => store_ty,
                };
                let right = self.present_at_slot(right, Some(slot), body);
                self.absent_static_at_slot(right, Some(slot), body)?
            }
            // `x ??= v` and `x ||= v` test `x` as JavaScript does, `undefined`
            // included: an unproven module read there is not pending.
            AssignmentOperator::LogicalNullish => {
                self.take_unproven_read(body, target);
                body.push_expr(Expr {
                    kind: ExprKind::OptionalCoalesce {
                        optional: target,
                        fallback: right,
                    },
                    ty: self.non_nullish_type(target_ty).unwrap_or(target_ty),
                    span: self.span(assign.span.start, assign.span.end),
                })
            }
            AssignmentOperator::LogicalOr | AssignmentOperator::LogicalAnd => {
                if assign.operator == AssignmentOperator::LogicalOr {
                    self.take_unproven_read(body, target);
                }
                let span = self.span(assign.span.start, assign.span.end);
                let cond = self.lowered_condition_expression(target, span, body)?;
                let (then_expr, else_expr) = if assign.operator == AssignmentOperator::LogicalOr {
                    (target, right)
                } else {
                    (right, target)
                };
                body.push_expr(Expr {
                    kind: ExprKind::Conditional {
                        cond,
                        then_expr,
                        else_expr,
                    },
                    ty: target_ty,
                    span,
                })
            }
            // Every compound assignment whose operator has a `BinOp` is the
            // same rule: `x op= y` is `x = x op y`, and the operator's own
            // semantics — JS int32 truncation for the bitwise and shift forms,
            // string concatenation for `+=` — come from the identical `BinOp`
            // the BINARY path lowers, so there is nothing per-operator to
            // decide here. Only `%=` and the six bitwise/shift forms were
            // missing, which is why Hono's `out |= aChar ^ bChar`
            // (`utils/buffer.ts`, constant-time string compare) was a blocker
            // while `out = out | (aChar ^ bChar)` next to it was not.
            // `**=` stays out because `BinOp` has no exponentiation arm; the
            // binary `**` lowers through its own path.
            AssignmentOperator::Addition
            | AssignmentOperator::Subtraction
            | AssignmentOperator::Multiplication
            | AssignmentOperator::Division
            | AssignmentOperator::Remainder
            | AssignmentOperator::ShiftLeft
            | AssignmentOperator::ShiftRight
            | AssignmentOperator::ShiftRightZeroFill
            | AssignmentOperator::BitwiseAnd
            | AssignmentOperator::BitwiseOR
            | AssignmentOperator::BitwiseXOR => {
                let op = match assign.operator {
                    AssignmentOperator::Addition => BinOp::Add,
                    AssignmentOperator::Subtraction => BinOp::Sub,
                    AssignmentOperator::Multiplication => BinOp::Mul,
                    AssignmentOperator::Division => BinOp::Div,
                    AssignmentOperator::Remainder => BinOp::Rem,
                    AssignmentOperator::ShiftLeft => BinOp::Shl,
                    AssignmentOperator::ShiftRight => BinOp::Shr,
                    AssignmentOperator::ShiftRightZeroFill => BinOp::UShr,
                    AssignmentOperator::BitwiseAnd => BinOp::BitAnd,
                    AssignmentOperator::BitwiseOR => BinOp::BitOr,
                    AssignmentOperator::BitwiseXOR => BinOp::BitXor,
                    other => {
                        return Err(SmeltError::unsupported(
                            self.span(assign.span.start, assign.span.end),
                            format!("assignment operator is not lowered yet: {other:?}"),
                        ));
                    }
                };
                self.assigned_operation(assign, PlaceOperator::Binary(op), target, right, body)
            }
            AssignmentOperator::Exponential => {
                self.assigned_operation(assign, PlaceOperator::Power, target, right, body)
            }
        };
        let mut observed_ty = Self::expr_ty(body, value);
        if assign.operator == AssignmentOperator::Assign
            && matches!(
                self.ctx.krate.types.get(observed_ty),
                Some(Type::Optional(..))
            )
            && is_always_present_value(&assign.right)
            && let Some(present) = self.checker_present_value_type(assign.right.span())
        {
            observed_ty = present;
        }
        // An element read into a local the program tests may be missing: its
        // type does not say the local holds one.
        if let Some(ExprKind::Index { receiver, .. }) = body.expr_at(value).map(|expr| &expr.kind)
            && matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, *receiver)),
                Some(Type::List(_))
            )
            && self
                .presence_test_at(self.expression_span(&assign.right))
                .is_some_and(|test| self.test_needs_absence(observed_ty, test))
        {
            observed_ty =
                smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, observed_ty);
        }
        self.apply_assignment_observed_type(&assign.left, observed_ty, body);
        Ok(value)
    }

    /// The value `target op= right` stores.
    ///
    /// The operator reads the place as any read of it there does: a missing
    /// record entry is `undefined`, and a narrowed one has the narrowed type.
    /// The store keeps the declared one.
    fn assigned_operation(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        op: PlaceOperator,
        target: smelt_hir::ExprId,
        right: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let current = self.record_current_value(target, body);
        let current = self.checker_narrowed_read(
            assign.left.span(),
            assign
                .left
                .as_member_expression()
                .map(MemberRead::of_target),
            current,
            body,
        );
        self.compound_value(op, current, right, assign.span, body)
    }

    /// Try to claim a straight-line `fn.prop = value` write onto a function-typed
    /// local for later callable-object construction.
    ///
    /// A function local carries no data fields, so a static-member write onto it
    /// only appears in the callable-object construction pattern: a local function
    /// (`debounced`) that receives `debounced.schedule = …`, `debounced.cancel =
    /// …` writes and is then returned at a callable-interface type. Instead of
    /// lowering the (fieldless) write, this collects `(property, value)` pairs in
    /// the local scope's callable-prop registry so the eventual callable-interface
    /// coercion can synthesize a typed `CallableObjectAssign` struct. The RHS is
    /// lowered into a fresh compiler local via `Stmt::Let` so its evaluation order
    /// and side effects are preserved exactly where the write appears, even though
    /// the write itself is deferred into the struct construction.
    ///
    /// Two shapes are documented punts the collection cannot claim:
    /// * a write outside the straight-line function body block (inside an `if`,
    ///   loop, or other nested block), because the field would need to become
    ///   `Optional` to model the maybe-unwritten case — this returns `Ok(false)`
    ///   and falls through to normal (pre-feature) assignment lowering, which
    ///   lowers the fieldless static-member write as a discarded statement; and
    /// * a write after the local has escaped (been read for anything other than
    ///   the consuming coercion), because the escaped view never saw the props —
    ///   this stays an `unsupported` diagnostic, guarding the construction path
    ///   from a silently mis-constructed value.
    ///
    /// Returns `Ok(true)` when the write was claimed (no statement is emitted),
    /// `Ok(false)` when normal assignment lowering should proceed.
    pub(in crate::lowering) fn try_collect_callable_local_prop(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        if assign.operator != AssignmentOperator::Assign {
            return Ok(false);
        }
        let AssignmentTarget::StaticMemberExpression(member) = &assign.left else {
            return Ok(false);
        };
        if member.optional {
            return Ok(false);
        }
        let Expression::Identifier(object) = &member.object else {
            return Ok(false);
        };
        let Some(local) = self.scope.lookup(object.name.as_str()) else {
            return Ok(false);
        };
        let Some(local_ty) = Self::local_ty_checked(body, local) else {
            return Ok(false);
        };
        if !matches!(self.ctx.krate.types.get(local_ty), Some(Type::Function(_))) {
            return Ok(false);
        }
        let span = self.span(assign.span.start, assign.span.end);
        if block != body.root {
            // Conditional / nested-block write: the feature only claims
            // straight-line writes in the body root block, because modeling a
            // maybe-unwritten field would require weakening it to `Optional`.
            // Rather than blocking the whole crate, fall through to normal
            // assignment lowering — the pre-feature behavior where a fieldless
            // static-member write is lowered as a discarded statement. This
            // matches the design's "conditionals fall through + diagnostic"
            // punt (see specs/plans/callable-object-construction.md §5) and is
            // safe: the hard construction guard below only fires once props are
            // actually consumed into a typed callable-interface struct.
            return Ok(false);
        }
        if self.scope.callable_local_escaped(local) {
            return Err(SmeltError::unsupported(
                span,
                "property writes onto a callable local after it escapes are not lowered yet",
            ));
        }
        let value = self.expression(&assign.right, body)?;
        let value_ty = Self::expr_ty(body, value);
        let value_local = body.push_local(LocalDecl {
            name: Some(
                self.ctx
                    .krate
                    .symbols
                    .intern_synthesized(&smelt_hir::SynthesizedName::new("__smelt_callable_prop")),
            ),
            ty: value_ty,
            mutable: false,
            span,
        });
        let value_pat = body.push_pattern(Pattern::Binding(value_local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: value_pat,
                ty: value_ty,
                value: Some(value),
            },
        );
        let value_read = body.push_expr(Expr {
            kind: ExprKind::Local(value_local),
            ty: value_ty,
            span,
        });
        let prop = self.intern_source_name(member.property.name.as_str());
        // Last write wins, in source order: the registry method owns that rule.
        self.scope
            .record_callable_prop(local, prop, value_read, span);
        Ok(true)
    }

    /// Turn property writes this body collected but never consumed into errors.
    ///
    /// [`Self::try_collect_callable_local_prop`] removes a `fn.prop = value`
    /// statement from the stream on the promise that a later
    /// callable-interface coercion rebuilds it as a struct field. When that
    /// coercion never fires the promise is broken: the write is gone from the
    /// output and nothing says so. That silent drop is exactly how a
    /// mis-lowered static property stays invisible, so a body that finishes
    /// with pending writes reports one diagnostic per collecting local rather
    /// than emitting a value that is missing its properties.
    ///
    /// Called at the end of every body that can collect writes, with the body's
    /// own registry still installed (before `restore_callable_prop_writes`
    /// hands the enclosing body's registry back).
    pub(in crate::lowering) fn report_unconsumed_callable_props(
        &self,
        errors: &mut Vec<SmeltError>,
    ) {
        for (span, props) in self.scope.unconsumed_callable_props() {
            let names = props
                .iter()
                .map(|prop| {
                    self.ctx
                        .krate
                        .symbols
                        .get(*prop)
                        .unwrap_or("<unknown>")
                        .to_owned()
                })
                .collect::<Vec<_>>()
                .join(", ");
            errors.push(SmeltError::unsupported(
                span,
                format!(
                    "property writes onto a callable local ({names}) were collected but never \
                     reached a callable-interface-typed position, so they would be dropped; \
                     declare the value at a named interface that carries those members"
                ),
            ));
        }
    }

    /// Synthesize a typed `CallableObjectAssign` when a callable local coerces to
    /// a callable-interface class.
    ///
    /// Consumes the property writes collected by
    /// [`Self::try_collect_callable_local_prop`] for the named function-typed
    /// local and bundles them with the base callable into an expression typed at
    /// the interface class `type_hint`. Returns `Ok(None)` (leaving the local's
    /// collected props intact) when there is no hint, the hint is not a callable
    /// interface, or the local collected no writes — so an ordinary identifier
    /// read proceeds normally.
    pub(in crate::lowering) fn try_consume_callable_local(
        &mut self,
        ident_name: &str,
        start: u32,
        end: u32,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(local) = self.scope.lookup(ident_name) else {
            return Ok(None);
        };
        // The position's own type hint decides the struct where there is one; a
        // position with no hint (a `return` from a function whose return type is
        // inferred) falls back to the callable interface the local was
        // *declared* at, which says the same thing the annotation said.
        let hint = match type_hint {
            Some(hint) => {
                if !self.type_is_callable_interface(hint) {
                    return Ok(None);
                }
                hint
            }
            None => match self.scope.callable_local_declared_interface(local) {
                Some(declared) if self.type_is_callable_interface(declared) => declared,
                _ => return Ok(None),
            },
        };
        let Some(props) = self.scope.take_callable_props(local) else {
            return Ok(None);
        };
        if props.is_empty() {
            // The local is *declared* at a callable interface but collected no
            // property writes, so there is nothing to bundle: the ordinary
            // identifier read (and whatever adapter the position applies) stays
            // in charge, exactly as before any write was collected.
            return Ok(None);
        }
        let base_ty = Self::local_ty_checked(body, local)
            .unwrap_or_else(|| self.erase_with(ErasureReason::MissingAnnotation, "callable local"));
        let callable = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: base_ty,
            span: self.span(start, end),
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::CallableObjectAssign {
                callable,
                props,
                spreads: Vec::new(),
            },
            ty: hint,
            span: self.span(start, end),
        })))
    }

    /// Return whether a type is a callable-interface class (a class whose
    /// interface declaration carries the synthetic `__smelt_call` field).
    pub(in crate::lowering) fn type_is_callable_interface(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        self.find_interface(*name).is_some_and(|interface| {
            interface
                .fields
                .iter()
                .any(|field| self.ctx.krate.symbols.get(field.name) == Some("__smelt_call"))
        })
    }

    /// The statement that stores `value` in `target`.
    ///
    /// Every spelling of a store (`=`, `op=`, `++`, in a statement or in an
    /// expression) goes through here, because two targets are an operation and
    /// not a place: `list.length`, whose store resizes the list
    /// ([`ExprKind::ListResize`]), and `super.x`, whose store calls the base
    /// class's setter ([`Self::super_store`]).
    pub(in crate::lowering) fn store_statement(
        &mut self,
        target: smelt_hir::ExprId,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Stmt {
        if let Some(store) = self.super_store(target, value, body) {
            return store;
        }
        let Some(&ExprKind::Len { operand: list }) = body.expr_at(target).map(|expr| &expr.kind)
        else {
            return Stmt::Assign { target, value };
        };
        let list = self.proved_array(list, body);
        let list_ty = Self::expr_ty(body, list);
        if !matches!(self.ctx.krate.types.get(list_ty), Some(Type::List(_))) {
            return Stmt::Assign { target, value };
        }
        let literal = match body.expr_at(value).map(|expr| &expr.kind) {
            Some(ExprKind::Literal(Literal::Float(length))) => Some(*length),
            _ => None,
        };
        // A length of zero only removes, and is the splice a program that
        // empties its list writes. A frozen list says which of the two it refuses.
        let (kind, ty) = if literal == Some(0.0_f64) && !self.ctx.sets_integrity_levels {
            let splice = ExprKind::ListSplice {
                list,
                start: value,
                delete_count: None,
                items: Vec::new(),
                mutate: true,
            };
            (splice, list_ty)
        } else {
            let resize = ExprKind::ListResize {
                list,
                length: value,
                length_checked: !literal.is_some_and(|length| {
                    length.fract() == 0.0_f64 && (0.0_f64..=f64::from(u32::MAX)).contains(&length)
                }),
            };
            (resize, self.ctx.krate.types.intern(Type::UNDEFINED))
        };
        Stmt::Expr(body.push_expr(Expr {
            kind,
            ty,
            span: Self::body_expr_span(body, target),
        }))
    }

    /// Lower a destructuring assignment statement (`[a, b] = [b, a]`,
    /// `({ x, ...rest } = point)`): one store per place, in source order.
    pub(in crate::lowering) fn destructuring_assignment_statement(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let Some(pattern) = DestructuringPattern::assigned(&assign.left) else {
            return Ok(false);
        };
        let value = self.expression(&assign.right, body)?;
        self.destructure(pattern, Some(value), None, false, body, block)?;
        Ok(true)
    }

    /// Lower a destructuring assignment used as a value: the stores, then the
    /// value that was taken apart.
    fn destructuring_assignment_value(
        &mut self,
        pattern: DestructuringPattern<'_, '_>,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(assign.span.start, assign.span.end);
        let block = body.push_block(span);
        let value = self.with_stmt_block(block, |this| {
            let source = this.expression(&assign.right, body)?;
            let value = this.held_value(source, span, body, block);
            this.destructure(pattern, Some(value), None, false, body, block)?;
            Ok::<_, SmeltError>(value)
        })?;
        if let Some(entry) = body.block_at_mut(block) {
            entry.tail = Some(value);
        }
        let ty = Self::expr_ty(body, value);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        }))
    }

    /// `value` in a compiler local of `block`, read from there.
    pub(in crate::lowering) fn held_value(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let local = self.evaluated_once("__smelt_destructure", value, span, body, block);
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }

    /// Store the part `value` of a destructured value into `place`.
    pub(in crate::lowering) fn store_destructured(
        &mut self,
        place: &AssignmentTarget<'_>,
        value: smelt_hir::ExprId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let store = if let Some(storage) = self.assignment_target_mutable_global(place) {
            self.keep_missing_element(value, storage.ty(), body);
            let ty = Self::expr_ty(body, value);
            let span = self.span(place.span().start, place.span().end);
            Stmt::Expr(self.static_target_store(storage, value, ty, span, body)?)
        } else {
            let target = self.assignment_target_expr(place, PrivateUse::Write, body)?;
            self.keep_missing_element(value, Self::expr_ty(body, target), body);
            self.store_statement(target, value, body)
        };
        body.push_stmt_to_block(block, store);
        self.apply_assignment_observed_type(place, Self::expr_ty(body, value), body);
        Ok(())
    }

    /// Type `read` as `T | undefined`, when it reads an element of a list and
    /// `place_ty`, the place it goes to, holds `undefined`: `[head] = xs` with
    /// `head: string | undefined` stores `undefined` for an empty `xs`.
    fn keep_missing_element(
        &mut self,
        read: smelt_hir::ExprId,
        place_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) {
        let types = &mut self.ctx.krate.types;
        if !smelt_hir::type_normalize::peel_optional(types, place_ty).1 {
            return;
        }
        let Some(&ExprKind::Index { receiver, .. }) = body.expr_at(read).map(|expr| &expr.kind)
        else {
            return;
        };
        if !matches!(
            types.get(Self::expr_ty(body, receiver)),
            Some(Type::List(_))
        ) {
            return;
        }
        if let Some(element) = body.expr_at_mut(read) {
            element.ty = smelt_hir::type_normalize::admit_undefined(types, element.ty);
        }
    }

    /// Record the observed type produced by assigning into an unknown local.
    ///
    /// TypeScript flow analysis narrows a variable's observed type after direct
    /// assignment even when its declaration started as `unknown` in Smelt's
    /// no-`any` model. Keeping this as a narrowing fact preserves the local's
    /// declared storage type while allowing later reads in the same flow to be
    /// lowered with the assigned value type.
    pub(in crate::lowering) fn apply_assignment_observed_type(
        &mut self,
        target: &AssignmentTarget<'_>,
        observed_ty: smelt_hir::TypeId,
        body: &Body,
    ) {
        let AssignmentTarget::AssignmentTargetIdentifier(identifier) = target else {
            return;
        };
        let name = identifier.name.as_str();
        let Some(local) = self.scope.lookup(name) else {
            return;
        };
        let base_ty = Self::local_ty(body, local);
        // Writing through a narrowed local invalidates the prior flow fact: a new
        // value may inhabit a different union arm (or leave the narrowed subset
        // entirely), so any stale narrowing must be reconciled before later reads
        // project it into a concrete arm. When the observed value's type is a
        // member of the narrowed union (or matches it exactly) the fact is
        // refined to the observed type; otherwise it is reset to the declared
        // storage type so codegen falls back to the erased/full-union shape.
        if let Some(current) = self.narrowed_type(name)
            && current != observed_ty
        {
            // A value outside the current narrowing may still be one arm of
            // the declared type (`u = 5; ..; u = "x"` on a `number | string |
            // undefined`): it narrows afresh from the declared type, as `tsc`
            // types it.
            if self.type_is_narrowing_of(observed_ty, current) {
                self.apply_narrowing(name.to_owned(), observed_ty);
            } else if let Some(arm) = self.optional_inner_for_narrowing(base_ty, observed_ty) {
                self.apply_narrowing(name.to_owned(), arm);
            } else if matches!(self.ctx.krate.types.get(base_ty), Some(Type::Union(_)))
                && self.type_is_narrowing_of(observed_ty, base_ty)
            {
                self.apply_narrowing(name.to_owned(), observed_ty);
            } else {
                self.invalidate_narrowing(name, base_ty);
            }
            return;
        }
        // Assigning a provably non-null value into an optional local narrows it
        // to the non-optional inner type for later reads in this flow. This is
        // the `x = x ?? default` / `x = x!` defaulting idiom: the declared
        // storage stays `Optional`, but subsequent reads (`let i = x; i + 1`)
        // must see the concrete inner type instead of `Option<T>`. A later
        // assignment of a possibly-null value reconciles through the
        // narrowed-type branch above, so the fact cannot outlive its flow.
        if let Some(inner) = self.optional_inner_for_narrowing(base_ty, observed_ty) {
            self.apply_narrowing(name.to_owned(), inner);
            return;
        }
        // TypeScript's assignment narrowing, for a union local: assigning a
        // value of one arm narrows later reads in this flow to that arm, so
        // `input = input.toString()` makes `input` a `string` until the next
        // write or the end of the branch, as `tsc` types it. The storage keeps
        // the declared union; a narrowed read projects the arm.
        if observed_ty != base_ty
            && matches!(self.ctx.krate.types.get(base_ty), Some(Type::Union(_)))
            && self.type_is_narrowing_of(observed_ty, base_ty)
        {
            self.apply_narrowing(name.to_owned(), observed_ty);
            return;
        }
        if self.ctx.krate.types.get(base_ty) != Some(&Type::Unknown) {
            return;
        }
        if self.ctx.krate.types.get(observed_ty) == Some(&Type::Unknown) {
            return;
        }
        // A local declared with an explicit `any` annotation stays pinned to the
        // erased `Unknown` boundary by source spelling. Narrowing it to a concrete
        // assignment's type would let later writes through the boundary (e.g.
        // `obj.b = obj` where `obj` is a self-referential `any`) demand a concrete
        // record value type that the erased shape cannot supply.
        if self.scope.is_explicit_any(local) {
            return;
        }
        self.apply_narrowing(name.to_owned(), observed_ty);
    }

    /// Return the non-optional inner type when an assignment removes optionality.
    ///
    /// Applies when the declared storage is `Optional(inner)` and the assigned
    /// value's type is provably non-null and inhabits `inner` — either an exact
    /// match, or (when `inner` is itself a union) a member of it. Returns `None`
    /// when the value could still be null/undefined (the local keeps its
    /// optional storage type) so this never hides a real optional value.
    fn optional_inner_for_narrowing(
        &self,
        base_ty: smelt_hir::TypeId,
        observed_ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        if !matches!(self.ctx.krate.types.get(base_ty), Some(Type::Optional(..))) {
            return None;
        }
        // Every optional layer: a `T | null | undefined` assigned a `T` holds
        // the `T`.
        let inner_ty = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, base_ty).0;
        if matches!(
            self.ctx.krate.types.get(observed_ty),
            Some(Type::Optional(..) | Type::None(_) | Type::Unknown)
        ) {
            return None;
        }
        if observed_ty == inner_ty {
            return Some(inner_ty);
        }
        if matches!(
            self.ctx.krate.types.get(inner_ty),
            Some(Type::Union(items)) if items.contains(&observed_ty)
        ) {
            return Some(observed_ty);
        }
        None
    }

    /// Return whether `candidate` is compatible with a `current` narrowed type.
    ///
    /// Assignment refinement only keeps a narrowing when the assigned value is
    /// provably still inside the narrowed set: an exact type match, or a union
    /// member of the current narrowing. Anything else is treated as escaping the
    /// narrowed subset and triggers invalidation.
    fn type_is_narrowing_of(
        &self,
        candidate: smelt_hir::TypeId,
        current: smelt_hir::TypeId,
    ) -> bool {
        if candidate == current {
            return true;
        }
        matches!(
            self.ctx.krate.types.get(current),
            Some(Type::Union(items)) if items.contains(&candidate)
        )
    }

    /// Drop the active narrowing for `name` by pinning `base_ty` in this scope.
    ///
    /// The narrowing stack is a stack of branch scopes and `narrowed_type` reads
    /// the innermost hit. Pinning the declared storage type in the *current*
    /// scope shadows any narrowing recorded here or in an enclosing scope, so
    /// later reads in this flow see the widened (erased/full-union) shape. The
    /// shadow is scoped: when the branch pops, an enclosing-scope narrowing that
    /// legitimately still holds on the other control-flow path is restored.
    fn invalidate_narrowing(&mut self, name: &str, base_ty: smelt_hir::TypeId) {
        self.apply_narrowing(name.to_owned(), base_ty);
    }

    /// Extract target and value from increment/decrement expression.
    pub(in crate::lowering) fn update_parts(
        &mut self,
        update: &oxc::ast::ast::UpdateExpression<'_>,
        body: &mut Body,
    ) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let target = self.simple_assignment_target_expr(&update.argument, body)?;
        let current = self.updated_operand(update, target, body);
        let op = match update.operator {
            UpdateOperator::Increment => BinOp::Add,
            UpdateOperator::Decrement => BinOp::Sub,
        };
        let value = self.stepped_value(op, current, update.span, body);
        Ok((target, value))
    }

    /// The place `target` that `update` counts, as any read of it there has it:
    /// a record read may miss its key, and the tests around it narrow it.
    fn updated_operand(
        &mut self,
        update: &oxc::ast::ast::UpdateExpression<'_>,
        target: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let current = self.record_current_value(target, body);
        self.narrowed_update_operand(update, current, body)
    }

    /// The number `update` answers after its write when it is a postfix one: the
    /// place before the write.
    fn counted_operand(
        &mut self,
        update: &oxc::ast::ast::UpdateExpression<'_>,
        target: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let current = self.updated_operand(update, target, body);
        self.counted_value(current, update.span, body)
    }

    /// `current`, the value of the place `update` counts, at the type the tests
    /// around it leave.
    fn narrowed_update_operand(
        &mut self,
        update: &oxc::ast::ast::UpdateExpression<'_>,
        current: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        self.checker_narrowed_read(
            update.argument.span(),
            update
                .argument
                .as_member_expression()
                .map(MemberRead::of_target),
            current,
            body,
        )
    }

    /// Lower prefix and postfix increment/decrement used as expression values.
    ///
    /// JavaScript returns the old value for postfix updates and the updated
    /// value for prefix updates. Variable initializers defer postfix assignments
    /// until after their binding statement so the initializer observes the old
    /// value; other expression contexts emit in their owning statement block.
    pub(in crate::lowering) fn update_expression(
        &mut self,
        update: &oxc::ast::ast::UpdateExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // A `++`/`--` of a lifted mutable global desugars to a `GlobalSet` that
        // preserves JavaScript's prefix (new value) / postfix (old value)
        // result semantics.
        if let Some(expr) = self.try_global_update_expression(update, body, true)? {
            return Ok(self.checker_narrowed_read(update.span, None, expr, body));
        }
        let (target, value) = self.update_parts(update, body)?;
        let span = self.span(update.span.start, update.span.end);

        // Postfix in a variable-initializer position defers its store until after
        // the binding statement runs, so a lazy re-read of `target` still observes
        // the pre-increment value. This is the only case that may safely return the
        // bare `target` read.
        if !update.prefix {
            let store = self.store_statement(target, value, body);
            match self.defer_postfix_update(store) {
                Ok(()) => return Ok(self.counted_operand(update, target, body)),
                // Updates are immediate here: the same store is emitted below,
                // after the old value is snapshotted.
                Err(_immediate) => {}
            }
        }

        // Otherwise the store must run inside the current statement block, *before*
        // the enclosing expression finishes evaluating (e.g. `arr[k++] = v` or
        // `y = x++`). A lazy re-read of `target` after the store would observe the
        // already-mutated value and pick up JavaScript's wrong result, so snapshot
        // the correct result value into a temporary and evaluate to it: postfix
        // yields the pre-increment value, prefix the post-increment value.
        // Snapshot expression captured before the store: postfix keeps the old
        // `target` read; prefix keeps the incremented `value`.
        let snapshot = if update.prefix {
            value
        } else {
            self.counted_operand(update, target, body)
        };
        let result_ty = Self::expr_ty(body, snapshot);
        let temp_local = body.push_local(LocalDecl {
            name: Some(
                self.ctx
                    .krate
                    .symbols
                    .intern_synthesized(&smelt_hir::SynthesizedName::new("__smelt_update_tmp")),
            ),
            ty: result_ty,
            mutable: false,
            span,
        });
        let temp_pat = body.push_pattern(Pattern::Binding(temp_local));
        // For prefix the store writes the snapshotted new value (a fresh read of
        // the temp) so the increment is not recomputed; for postfix the store
        // writes `value`, which reads the still-old `target` at store time and
        // increments it.
        let store_value = if update.prefix {
            body.push_expr(Expr {
                kind: ExprKind::Local(temp_local),
                ty: result_ty,
                span,
            })
        } else {
            value
        };
        let let_stmt = Stmt::Let {
            pat: temp_pat,
            ty: result_ty,
            value: Some(snapshot),
        };
        let assign_stmt = self.store_statement(target, store_value, body);
        let result = body.push_expr(Expr {
            kind: ExprKind::Local(temp_local),
            ty: result_ty,
            span,
        });
        let answered = self.evaluated_in_place(body, span, [let_stmt, assign_stmt], result);
        Ok(self.checker_narrowed_read(update.span, None, answered, body))
    }

    /// `statements` then `value`, as one expression evaluated where it stands.
    ///
    /// A store inside an expression runs between its siblings: in `f(a, a++)` the
    /// first argument reads `a` before the store. The statement sink runs ahead of
    /// the whole enclosing statement, which would put the store before that read.
    pub(in crate::lowering) fn evaluated_in_place(
        &mut self,
        body: &mut Body,
        span: Span,
        statements: impl IntoIterator<Item = Stmt>,
        value: smelt_hir::ExprId,
    ) -> smelt_hir::ExprId {
        let block = body.push_block(span);
        self.with_stmt_block(block, |this| {
            for statement in statements {
                this.push_stmt_to_sink(body, statement);
            }
        });
        if let Some(entry) = body.block_at_mut(block) {
            entry.tail = Some(value);
        }
        let ty = Self::expr_ty(body, value);
        body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        })
    }

    /// Whether an assignment operator is one of the three LOGICAL assignments,
    /// which store conditionally and therefore lower through
    /// [`Self::lower_logical_assignment`] rather than through
    /// [`Self::assignment_parts`].
    pub(in crate::lowering) const fn is_logical_assignment_operator(
        operator: AssignmentOperator,
    ) -> bool {
        matches!(
            operator,
            AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalNullish
        )
    }

    /// The current-value read a logical assignment tests, with an absent
    /// record key reading as `undefined`.
    ///
    /// `SmeltRecord::get` already answers `Option<V>`; a read whose declared
    /// type is `V` is the one that appends `unwrap_or(<default>)`. So a record
    /// element read for `Record<string, number>` answered `0` for a key that
    /// was never written, and `rec[key] ??= 2` saw a non-nullish `0` and never
    /// assigned. Declaring the read `Optional(V)` is what makes absence say
    /// `undefined`, which is what JavaScript reads there.
    ///
    /// Only the read the OPERATOR tests changes; the plain read keeps its
    /// declared type, so no other expression in the crate moves.
    fn logical_assignment_current_read(
        &mut self,
        target: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let target_ty = Self::expr_ty(body, target);
        if matches!(
            self.ctx.krate.types.get(target_ty),
            Some(Type::Optional(..))
        ) {
            return target;
        }
        let Some(target_expr) = body.expr_at(target) else {
            return target;
        };
        let span = target_expr.span;
        // `record.key ??= v` reads the key as `record["key"] ??= v` does.
        if matches!(target_expr.kind, ExprKind::Field { .. }) {
            let copy = target_expr.clone();
            let read = body.push_expr(copy);
            let current = self.record_lookup(read, body);
            // A property that is no lookup stays a property, and is the target
            // itself, read once.
            let is_lookup = body
                .expr_at(current)
                .is_some_and(|found| !matches!(found.kind, ExprKind::Field { .. }));
            return if is_lookup { current } else { target };
        }
        let ExprKind::Index { receiver, index } = target_expr.kind else {
            return target;
        };
        let receiver_ty = Self::expr_ty(body, receiver);
        // A record key and an array index both read `undefined` when absent
        // (`queue[n] ||= []` on a sparse `T[][]`, Hono's trie-router
        // `curNodesQueue`), so the current value is the element read's
        // OPTIONAL form for either receiver. At the declared element type an
        // always-truthy element (`T[]`) folded the test to "keep" and the
        // store never ran.
        let Some(&Type::Dict(_, value_ty) | &Type::List(value_ty)) =
            self.ctx.krate.types.get(receiver_ty)
        else {
            return target;
        };
        let optional_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Optional(value_ty, smelt_hir::Absence::Undefined));
        body.push_expr(Expr {
            kind: ExprKind::Index { receiver, index },
            ty: optional_ty,
            span,
        })
    }

    /// Lower `t ||= v`, `t &&= v` and `t ??= v` as the CONDITIONAL store the
    /// language specifies, in statement or expression position.
    ///
    /// `t ||= v` is `t || (t = v)`: the store runs only when the test fails, so
    /// a logical assignment to an absent record key writes the key for `||=`
    /// and `??=` and leaves it absent for `&&=`. Lowering all three as the
    /// unconditional `t = (test ? t : v)` instead made `rec[key] &&= 9` CREATE
    /// the key it was supposed to leave alone, and together with a
    /// default-valued read of an absent key it made `rec[key] ??= 2` store
    /// nothing at all.
    ///
    /// One rule for all three operators, both positions, and every target
    /// shape: locals, fields and record elements. `want_value` says whether the
    /// surrounding expression needs the assignment's value; a statement
    /// discards it, and then neither the else arm nor the result temporary is
    /// emitted.
    ///
    /// The right-hand side is lowered INSIDE the then block, so its own
    /// statements and side effects belong to the branch that stores: a logical
    /// assignment does not evaluate its right side when the test keeps the
    /// current value.
    ///
    /// The caller must have checked [`Self::is_logical_assignment_operator`].
    pub(in crate::lowering) fn lower_logical_assignment(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
        target_block: Option<smelt_hir::BlockId>,
        want_value: bool,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(assign.span.start, assign.span.end);
        let target = self.assignment_target_expr(&assign.left, PrivateUse::Read, body)?;
        let target_ty = Self::expr_ty(body, target);
        let current = self.logical_assignment_current_read(target, body);
        let current_ty = Self::expr_ty(body, current);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        // Whether to STORE, which is the negation of "keep the current value":
        // `||=` stores when the current value is falsy, `&&=` when it is truthy,
        // `??=` when it is `null` or `undefined` (`== null`, the one comparison
        // true for both).
        let should_store = match assign.operator {
            AssignmentOperator::LogicalNullish => {
                let none = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty: current_ty,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Eq,
                        lhs: current,
                        rhs: none,
                    },
                    ty: bool_ty,
                    span,
                })
            }
            AssignmentOperator::LogicalAnd => {
                self.lowered_condition_expression(current, span, body)?
            }
            _ => {
                let truthy = self.lowered_condition_expression(current, span, body)?;
                body.push_expr(Expr {
                    kind: ExprKind::UnaryOp {
                        op: smelt_hir::UnaryOp::Not,
                        operand: truthy,
                    },
                    ty: bool_ty,
                    span,
                })
            }
        };
        let right_hint = match assign.operator {
            AssignmentOperator::LogicalNullish => self.non_nullish_type(target_ty),
            _ => Some(target_ty),
        };
        // The VALUE of `x ??= v` is never nullish: either the store happened and
        // the value is `v`, or it did not and `x` was already non-nullish. So
        // the expression's type is `NonNullable<typeof x>` joined with
        // `typeof v`, which is what TypeScript gives it — not the target's own
        // optional surface. Keeping the optional there made
        // `cond ? headers : (maybeHeaders ??= new Headers())` a join of
        // `Headers` and `Headers | undefined`, which the ternary's type chain
        // then had to reconcile; with the nullish arm removed the two branches
        // are simply the same type. `||=` and `&&=` keep the target type,
        // because their value CAN be the falsy/short-circuited original.
        let result_ty = if matches!(assign.operator, AssignmentOperator::LogicalNullish) {
            self.non_nullish_type(target_ty).unwrap_or(target_ty)
        } else {
            target_ty
        };
        // The result temporary is declared before the branch and assigned in
        // both arms, which is the shape the emitter already renders for a
        // conditionally produced value (`let mut _smelt_tmp_N: T;`).
        let result_local = want_value.then(|| {
            body.push_local(LocalDecl {
                name: Some(self.ctx.krate.symbols.intern_synthesized(
                    &smelt_hir::SynthesizedName::new(format!(
                        "__smelt_logical_{}",
                        body.locals.len()
                    )),
                )),
                ty: result_ty,
                mutable: true,
                span,
            })
        });
        let then_block = body.push_block(span);
        let right = self.with_stmt_block(then_block, |this| {
            this.expression_with_hint(&assign.right, body, right_hint)
        })?;
        let right_ty = Self::expr_ty(body, right);
        // The stored value is bound once: the right side may construct, and
        // writing it to both the target and the result temporary would build it
        // twice.
        let right_local = body.push_local(LocalDecl {
            name: Some(self.ctx.krate.symbols.intern_synthesized(
                &smelt_hir::SynthesizedName::new(format!(
                    "__smelt_logical_value_{}",
                    body.locals.len()
                )),
            )),
            ty: right_ty,
            mutable: false,
            span,
        });
        let right_pat = body.push_pattern(Pattern::Binding(right_local));
        body.push_stmt_to_block(
            then_block,
            Stmt::Let {
                pat: right_pat,
                ty: right_ty,
                value: Some(right),
            },
        );
        let stored = body.push_expr(Expr {
            kind: ExprKind::Local(right_local),
            ty: right_ty,
            span,
        });
        let store = self.store_statement(target, stored, body);
        body.push_stmt_to_block(then_block, store);
        let else_block = result_local.map(|result_local| {
            let stored_result = body.push_expr(Expr {
                kind: ExprKind::Local(result_local),
                ty: target_ty,
                span,
            });
            let stored_again = body.push_expr(Expr {
                kind: ExprKind::Local(right_local),
                ty: right_ty,
                span,
            });
            body.push_stmt_to_block(
                then_block,
                Stmt::Assign {
                    target: stored_result,
                    value: stored_again,
                },
            );
            // The kept value is the target's own declared-type read: this arm
            // runs only when the test kept the current value, so it is there.
            let else_block = body.push_block(span);
            let kept_result = body.push_expr(Expr {
                kind: ExprKind::Local(result_local),
                ty: target_ty,
                span,
            });
            body.push_stmt_to_block(
                else_block,
                Stmt::Assign {
                    target: kept_result,
                    value: target,
                },
            );
            else_block
        });
        if let Some(result_local) = result_local {
            let pat = body.push_pattern(Pattern::Binding(result_local));
            let declare = Stmt::Let {
                pat,
                ty: target_ty,
                value: None,
            };
            self.push_logical_assignment_stmt(body, target_block, declare);
        }
        let branch = Stmt::If {
            cond: should_store,
            then_block,
            else_block,
        };
        self.push_logical_assignment_stmt(body, target_block, branch);
        Ok(result_local.map(|result_local| {
            body.push_expr(Expr {
                kind: ExprKind::Local(result_local),
                ty: result_ty,
                span,
            })
        }))
    }

    /// Push one statement of a lowered logical assignment into the block that
    /// owns it: the caller's block when it named one, otherwise the block the
    /// surrounding expression is being lowered into.
    fn push_logical_assignment_stmt(
        &self,
        body: &mut Body,
        target_block: Option<smelt_hir::BlockId>,
        stmt: Stmt,
    ) {
        let block = target_block.unwrap_or_else(|| self.stmt_sink_block(body));
        body.push_stmt_to_block(block, stmt);
    }

    /// Lower an assignment used as an expression VALUE, store included.
    ///
    /// JavaScript's assignment is an expression whose value is the assigned
    /// value and whose effect is the store - `const child = (rec[key] ||= new
    /// Node())` both writes the record and evaluates to the child. Both halves
    /// matter in expression position, for every operator and every target.
    ///
    /// The store must run inside the current statement block, before the
    /// enclosing expression finishes evaluating, and the result must be a value
    /// snapshotted BEFORE the store: a lazy re-read of the target after the
    /// store would evaluate the target's own subexpressions a second time. This
    /// is the same shape [`Self::update_expression`] uses for `x++`, which is
    /// where the correct handling already lived.
    pub(in crate::lowering) fn assignment_expression_value(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // `||=`, `&&=` and `??=` store CONDITIONALLY, so they have their own
        // rule; every other operator stores unconditionally and evaluates to
        // the stored value.
        if Self::is_logical_assignment_operator(assign.operator)
            && let Some(value) = self.lower_logical_assignment(assign, body, None, true)?
        {
            return Ok(value);
        }
        if let Some(pattern) = DestructuringPattern::assigned(&assign.left) {
            return self.destructuring_assignment_value(pattern, assign, body);
        }
        let (target, value) = self.assignment_parts(assign, body)?;
        // The stored value expression is what the surrounding expression
        // evaluates to. One expression id, referenced by the store and by the
        // result: MIR lowers an expression once into its own temporary, so this
        // neither re-evaluates the right-hand side nor needs a temporary of its
        // own here.
        let span = self.span(assign.span.start, assign.span.end);
        let assign_stmt = self.store_statement(target, value, body);
        let stored = self.evaluated_in_place(body, span, [assign_stmt], value);
        Ok(self.written_value(assign, stored, body))
    }

    /// `stored`, the value `assign` stored, as the expression answers it. A
    /// compound operator stores what the arm it met gives, and TypeScript types
    /// the expression by the narrowed one: a use that needs that type checks it.
    pub(in crate::lowering) fn written_value(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        stored: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if assign.operator == AssignmentOperator::Assign
            || Self::is_logical_assignment_operator(assign.operator)
        {
            return stored;
        }
        self.checker_narrowed_read(assign.span, None, stored, body)
    }

    /// The variable `read` reads, as it is declared, when a literal field tells
    /// the arms of its union apart, or those a test left there: what the test left
    /// says nothing about the value an assignment gives it.
    fn whole_union_place(&self, read: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let whole = Self::as_declared(read, body);
        let is_apart = |place| self.arms_told_apart(Self::expr_ty(body, place));
        if is_apart(whole) || is_apart(read) {
            whole
        } else {
            read
        }
    }

    /// Convert assignment target to expression.
    pub(in crate::lowering) fn assignment_target_expr(
        &mut self,
        target: &AssignmentTarget<'_>,
        private_use: PrivateUse,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match target {
            AssignmentTarget::AssignmentTargetIdentifier(ident) => {
                let (start, end) = (ident.span.start, ident.span.end);
                let read = self.identifier_expression(ident.name.as_str(), start, end, body)?;
                Ok(self.whole_union_place(read, body))
            }
            AssignmentTarget::StaticMemberExpression(member) => {
                self.static_member_assignment_target(member, body)
            }
            AssignmentTarget::PrivateFieldExpression(member) => self.private_field_member(
                &member.object,
                (member.field.name.as_str(), private_use),
                member.span,
                body,
            ),
            AssignmentTarget::ComputedMemberExpression(member) => {
                let read = self.computed_member(member, body)?;
                let span = self.span(member.span.start, member.span.end);
                self.refuse_tuple_element_target(read, span, body)?;
                Ok(self.record_entry_place(read, body))
            }
            _ => Err(SmeltError::unsupported(
                self.span(target.span().start, target.span().end),
                "assignment target must be a local, field, or index expression",
            )),
        }
    }

    /// Convert simple assignment target to expression.
    pub(in crate::lowering) fn simple_assignment_target_expr(
        &mut self,
        target: &SimpleAssignmentTarget<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match target {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(ident) => self
                .identifier_expression(ident.name.as_str(), ident.span.start, ident.span.end, body),
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                self.static_member_assignment_target(member, body)
            }
            SimpleAssignmentTarget::PrivateFieldExpression(member) => self.private_field_member(
                &member.object,
                (member.field.name.as_str(), PrivateUse::Read),
                member.span,
                body,
            ),
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                let read = self.computed_member(member, body)?;
                let span = self.span(member.span.start, member.span.end);
                self.refuse_tuple_element_target(read, span, body)?;
                Ok(self.record_entry_place(read, body))
            }
            _ => Err(SmeltError::unsupported(
                self.span(target.span().start, target.span().end),
                "update target must be a local, field, or index expression",
            )),
        }
    }

    /// Lower access to a private class field through the same field HIR as public fields.
    pub(in crate::lowering) fn private_field_member(
        &mut self,
        object: &Expression<'_>,
        (field_name, private_use): (&str, PrivateUse),
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let on_frame = self.tested_frame_name(field_name).is_some();
        let tested =
            self.on_private_class(object, (field_name, private_use), body, |this, tested| {
                // The test is the receiver's, so that the field stays a place.
                if on_frame {
                    this.tested_receiver(object, field_name, tested)
                } else {
                    this.private_field_member(object, (field_name, private_use), span, tested)
                }
                .map(Some)
            })?;
        if !on_frame && let Some(read) = tested {
            return Ok(read);
        }
        // `C.#n` (or `this.#n` in a static initializer or method) names a
        // private STATIC of the class, read like its public statics.
        if tested.is_none()
            && let Some(read) =
                self.static_member_read(object, &format!("#{field_name}"), span, body)?
        {
            return Ok(read);
        }
        let receiver = match tested {
            Some(frame) => frame,
            None => self.tested_receiver(object, field_name, body)?,
        };
        let receiver = self.private_receiver(receiver, field_name, private_use, body);
        let receiver_ty = Self::expr_ty(body, receiver);
        // A private name is not the property of the same spelling; see
        // `intern_private_name`.
        let field = self.intern_private_name(field_name);
        let ty = self.class_field_type(receiver_ty, field)?;
        Ok(body.push_expr(Expr {
            kind: ExprKind::Field { receiver, field },
            ty,
            span: self.span(span.start, span.end),
        }))
    }
}

/// Whether `value` evaluates to a value that is never `undefined` or `null`
/// whatever its operands are: a literal, a template, an array or object
/// literal, a `new`, or a function or class expression.
///
/// The checker's type of an assigned value narrows an optional local only for
/// these. TypeScript's own type is unsound elsewhere: without
/// `noUncheckedIndexedAccess` it types `record[key]` as present although a
/// missing key reads `undefined`, which Smelt models as an `Option` and must
/// keep (`node-parity/missing_record_key`).
fn is_always_present_value(value: &Expression<'_>) -> bool {
    matches!(
        value.without_parentheses(),
        Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::NewExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::ClassExpression(_)
    )
}
