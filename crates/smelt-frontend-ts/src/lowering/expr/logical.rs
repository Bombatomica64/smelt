//! Logical and nullish operators in value position: `&&`, `||`, `??` and the types
//! their fallbacks join to.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_text;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::{
    BinOp, Body, Expr, ExprKind, Expression, Literal, LocalDecl, LogicalOperator, ModuleBuilder,
    Pattern, PrimitiveCastOp, SmeltError, Stmt, Type,
};
use oxc::ast::ast::MemberExpression;
use oxc::span::GetSpan;
use smelt_hir::ErasureReason;

/// Outcome of the `match || [..]` rule
/// (`ModuleBuilder::match_or_array_fallback_expression`).
pub(in crate::lowering) enum MatchArrayFallback {
    /// The left operand is not a regex match; the fallback was not lowered.
    NotMatch,
    /// The left operand is a match but the lowered fallback is not a list.
    NotArray(smelt_hir::ExprId),
    /// The whole `||` expression, typed as the match's array view.
    Selected(smelt_hir::ExprId),
}

impl ModuleBuilder<'_> {
    /// Lower a logical expression.
    pub(in crate::lowering) fn logical_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // The `(typeof X === 'object' && X) || ...` global-detection chain folds
        // to the global-object value before ordinary `||` lowering, so the dead
        // absent-alias clauses (e.g. `&& window`) are never lowered.
        if let Some(expr) = self.global_detection_chain_expression(logical, body) {
            return Ok(expr);
        }
        // A guard the profile already decides short-circuits the whole
        // expression BEFORE any value-shape helper runs, because several of them
        // lower the right operand first (`logical_and_value_fallback_expression`
        // does) and the dead operand is exactly the one that cannot be lowered.
        if let Some(expr) = self.short_circuited_static_guard(logical, body) {
            return Ok(expr);
        }
        if let Some(expr) = self.assertion_view_guard(logical, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.selection_from_narrowed_place(logical, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.logical_or_fallback_expression(logical, body)? {
            return Ok(expr);
        }
        if logical.operator == LogicalOperator::Coalesce {
            return self.nullish_coalesce_expression(logical, body, None);
        }
        let op = if logical.operator == LogicalOperator::And {
            BinOp::And
        } else {
            BinOp::Or
        };
        let lhs = self.expression(&logical.left, body)?;
        if let Some(expr) = self.selection_from_claim(logical, lhs, body)? {
            return Ok(expr);
        }
        let lhs = if op == BinOp::Or {
            self.asserted_read_or_absent(lhs, body)
        } else {
            lhs
        };
        if let Some(expr) = Self::short_circuited_logical_operand(logical, lhs, body) {
            return Ok(expr);
        }
        let rhs = self.expression(&logical.right, body)?;
        let span = self.span(logical.span.start, logical.span.end);
        if let Some(expr) = self.logical_operand_value_expression(logical, body, lhs, rhs)? {
            return Ok(expr);
        }
        let ty = self.ctx.krate.types.intern(Type::Bool);
        Ok(body.push_expr(Expr {
            kind: ExprKind::BinOp { op, lhs, rhs },
            ty,
            span,
        }))
    }

    /// `o.v || other`, `o.v && other` and `o.v ?? other`, where flow analysis
    /// narrowed the place `o.v`; `None` for any other left operand.
    ///
    /// The operator chooses by the value the place holds now, which a second name
    /// may have changed since the test, so it reads the declared type. The
    /// expression still has the type TypeScript gives it: that is a flow
    /// narrowing of the choice, as the left operand's was of the place.
    pub(in crate::lowering) fn selection_from_narrowed_place(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.checker_narrows_member(&logical.left) {
            return Ok(None);
        }
        let mark = self.speculation_mark(body);
        let left = self.expression(&logical.left, body)?;
        let chosen = self.selection_from_place(logical, left, body)?;
        if chosen.is_none() {
            self.roll_back_to(mark, body);
        }
        Ok(chosen)
    }

    /// [`Self::selection_from_place`] of the erased answer of a call
    /// (`crate::lowering::claimed_results`), which any call may have: `left` is lowered
    /// already.
    pub(in crate::lowering) fn selection_from_claim(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        left: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.claimed_answer(left, body).is_none() {
            return Ok(None);
        }
        let span = self.span(logical.span.start, logical.span.end);
        self.claimed_as(Self::body_expr_span(body, left), span);
        self.selection_from_place(logical, left, body)
    }

    /// The operator over the place that `left`, its left operand, reads; `None`
    /// where flow analysis narrowed nothing, or the operands have no choice in
    /// common.
    fn selection_from_place(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        left: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(place) = body.flow_narrowed(left) else {
            return Ok(None);
        };
        // The item or entry a test found may be gone since: then it is `undefined`.
        let place = self.optionalize_index_receiver(place, body);
        let left_ty = Self::expr_ty(body, left);
        let place_ty = Self::expr_ty(body, place);
        let present =
            |this: &Self, ty| smelt_hir::type_normalize::peel_optional(&this.ctx.krate.types, ty).0;
        let is_coalesce = logical.operator == LogicalOperator::Coalesce;
        let erased = self.ctx.krate.types.get(place_ty) == Some(&Type::Unknown);
        if is_coalesce && !erased && !self.is_nullishable_type(place_ty) {
            return Ok(Some(left));
        }
        let hint = present(self, left_ty);
        let right = self.expression_with_hint(&logical.right, body, Some(hint))?;
        let right_ty = Self::expr_ty(body, right);
        let span = self.span(logical.span.start, logical.span.end);
        let chosen = if is_coalesce {
            let place_arm = present(self, place_ty);
            let ty = self.union_of_member_types(&[place_arm, right_ty]);
            body.push_expr(Expr {
                kind: ExprKind::OptionalCoalesce {
                    optional: place,
                    fallback: right,
                },
                ty,
                span,
            })
        } else {
            let ty = self
                .logical_operand_type(logical, place_ty, right_ty)
                .map(|ty| self.choice_with_absence(logical.operator, ty, place_ty, right_ty));
            let chosen = match ty {
                Some(ty) => self.logical_choice(logical, body, place, right, ty)?,
                None => None,
            };
            let Some(chosen) = chosen else {
                return Ok(None);
            };
            chosen
        };
        let left_arm = if is_coalesce { hint } else { left_ty };
        let ty = self.union_of_member_types(&[left_arm, right_ty]);
        Ok(Some(if ty == Self::expr_ty(body, chosen) {
            chosen
        } else {
            body.push_flow_narrowing(chosen, ty, span)
        }))
    }

    /// The type of `left || right` or `left && right`, `ty` as it stands, over an
    /// optional `left`: the absences it can have are absences, not arms of a
    /// union, and `||` answers `left` only where that is present.
    fn choice_with_absence(
        &mut self,
        operator: LogicalOperator,
        ty: smelt_hir::TypeId,
        left: smelt_hir::TypeId,
        right: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let present = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, left).0;
        if present == left {
            return ty;
        }
        let left_arm = if operator == LogicalOperator::Or {
            present
        } else {
            left
        };
        self.union_of_member_types(&[left_arm, right])
    }

    /// Fold `<statically decided guard> && <dead operand>` (and the `||` mirror)
    /// to the guard's constant, without lowering the dead operand at all.
    ///
    /// JavaScript never evaluates the right operand of a `&&` whose left operand
    /// is falsy, nor of a `||` whose left operand is truthy. Smelt folds
    /// existence guards against the target profile to a constant, so the dead
    /// operand is routinely one that CANNOT be lowered — es-toolkit's `isBrowser`
    /// reads `window?.document` behind `typeof window !== 'undefined'`, and the
    /// non-DOM profile provides no `window` binding on purpose. Visiting it
    /// anyway turned a correctly-folded `false` into an `unresolved identifier`
    /// blocker that aborted the whole crate build.
    ///
    /// [`Self::static_guard_value`] answers from the AST alone, so this runs
    /// before the value-shape helpers — several of which lower the right operand
    /// first — and costs one pattern match when it does not apply.
    pub(in crate::lowering) fn short_circuited_static_guard(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let value = self.static_guard_value(&logical.left)?;
        let decides = match logical.operator {
            LogicalOperator::And => !value,
            LogicalOperator::Or => value,
            LogicalOperator::Coalesce => false,
        };
        if !decides {
            return None;
        }
        let ty = self.ctx.krate.types.intern(Type::Bool);
        Some(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(value)),
            ty,
            span: self.span(logical.span.start, logical.span.end),
        }))
    }

    /// Return the whole `&&`/`||` result when the LEFT operand already decided it.
    ///
    /// JavaScript's logical operators short-circuit: the right operand of a
    /// `&&` whose left operand is falsy is never evaluated, and neither is the
    /// right operand of a `||` whose left operand is truthy. Smelt folds plenty
    /// of guards to a compile-time literal — a `typeof` probe against the target
    /// profile's absent globals is the common one — so lowering the dead operand
    /// would demand names that exist only in the branch JavaScript never takes.
    /// es-toolkit's `isBrowser` (`typeof window !== 'undefined' &&
    /// window?.document != null`) is the instance: `typeof window` folds to `false`
    /// for the non-DOM profile, which deliberately provides no `window` binding.
    ///
    /// Deliberately narrow: only a `bool` LITERAL left operand short-circuits,
    /// so this folds exactly the guards lowering already reduced to a constant
    /// and never speculates about a runtime value's truthiness. The folded
    /// result is the left operand itself, which is what JavaScript yields.
    fn short_circuited_logical_operand(
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        lhs: smelt_hir::ExprId,
        body: &Body,
    ) -> Option<smelt_hir::ExprId> {
        // A known answer may come after what gives it (`Self::after_evaluating`).
        let mut answer = lhs;
        while let Some(ExprKind::Block(block)) = body.expr_at(answer).map(|expr| &expr.kind)
            && let Some(tail) = body
                .blocks
                .get(block.0 as usize)
                .and_then(|block| block.tail)
        {
            answer = tail;
        }
        let Some(ExprKind::Literal(Literal::Bool(value))) =
            body.expr_at(answer).map(|expr| &expr.kind)
        else {
            return None;
        };
        let decides = match logical.operator {
            LogicalOperator::And => !value,
            LogicalOperator::Or => *value,
            LogicalOperator::Coalesce => false,
        };
        decides.then_some(lhs)
    }

    /// Lower `a && b` / `a || b` in a VALUE position to the operand JavaScript
    /// actually yields.
    ///
    /// JavaScript's logical operators are selectors, not boolean operators:
    /// `a && b` evaluates to `a` when `a` is falsy and to `b` otherwise, and
    /// `a || b` evaluates to `a` when `a` is truthy and to `b` otherwise. The
    /// static type of the whole expression is therefore the union of the two
    /// operand types, not `boolean`.
    ///
    /// Modelling it as a boolean throws the operand away. es-toolkit's
    /// `expect(error instanceof Error && error.message).toBe('test')` lowered to
    /// a `bool`, so the comparison against a string was statically false and the
    /// assertion folded to `!(false)` — a test that could never fail and never
    /// checked anything.
    ///
    /// Returns `None` (so the caller keeps the boolean `BinOp`) when:
    ///
    /// * both operands are already `bool`, which is the overwhelmingly common
    ///   case and where the boolean lowering is exactly right — widening it
    ///   would push ordinary guards through a union for nothing; or
    /// * the two operand types have no common lowered shape, i.e.
    ///   [`Self::conditional_branch_type`] (the same unification a ternary uses,
    ///   so `a && b` and `a ? b : a` agree) cannot merge them. Degrading to the
    ///   previous boolean shape keeps lowering succeeding where it succeeds
    ///   today rather than erasing the value to `unknown` to force a merge.
    ///
    /// The left operand is bound to a temporary first: it is read twice (once
    /// for the truthiness test, once as the selected value) and re-emitting the
    /// expression would evaluate it twice.
    pub(in crate::lowering) fn logical_operand_value_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (lhs_ty, rhs_ty) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        let Some(ty) = self.logical_operand_type(logical, lhs_ty, rhs_ty) else {
            return Ok(None);
        };
        self.logical_choice(logical, body, lhs, rhs, ty)
    }

    /// The type of the operand `a && b` or `a || b` answers, for operands of the
    /// types `lhs_ty` and `rhs_ty`; `None` for two booleans.
    fn logical_operand_type(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        lhs_ty: smelt_hir::TypeId,
        rhs_ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        if lhs_ty == bool_ty && rhs_ty == bool_ty {
            return None;
        }
        let ty = match self.conditional_branch_type(
            rhs_ty,
            lhs_ty,
            None,
            logical.span.start,
            logical.span.end,
        ) {
            Ok(ty) => ty,
            // No closer common shape exists (a `string` operand beside a
            // `number` one, say). TypeScript's answer for `a && b` is the
            // literal union of the operand types, and a generated union is a
            // concrete Rust enum — not erasure — so build it rather than
            // falling back to a boolean that discards the value.
            Err(_) => self
                .ctx
                .krate
                .types
                .intern(Type::Union(vec![lhs_ty, rhs_ty])),
        };
        // `conditional_branch_type` is allowed to answer `unknown` for a merge
        // it cannot name, which is right when an operand is ALREADY erased (the
        // `error instanceof Error && error.message` case, where `error` is
        // source `unknown`) and wrong when both operands are concrete: erasing
        // two known shapes to reconcile them is the avoidable erasure the ABI
        // rules forbid. A generated union names that merge exactly.
        Some(
            if self.ctx.krate.types.get(ty) == Some(&Type::Unknown)
                && !self.type_contains_unknown(lhs_ty)
                && !self.type_contains_unknown(rhs_ty)
            {
                self.ctx
                    .krate
                    .types
                    .intern(Type::Union(vec![lhs_ty, rhs_ty]))
            } else {
                ty
            },
        )
    }

    /// `lhs && rhs` or `lhs || rhs` as the choice it is, of the type `ty`. `None`
    /// for a left operand without a truthiness test.
    fn logical_choice(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        ty: smelt_hir::TypeId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(logical.span.start, logical.span.end);
        // `&&` answers its left operand only where that is falsy. An asserted
        // read is tested as the value it finds, and it throws for a missing
        // member where that value is then used at the declared type.
        let read = self.asserted_value(body, lhs);
        let asserted = (read != lhs).then(|| body.expr_at(lhs).cloned()).flatten();
        let (lhs, lhs_ty) = (read, Self::expr_ty(body, read));
        let name = self.intern_synthesized_name("smelt_logical");
        // The left operand is bound where the expression is evaluated: bound in
        // front of the statement, it would be read before the operands written
        // to its left (`f(reads, level.value && reads)`).
        let answer = self.lower_in_place(body, span, |this, arena| {
            let selector = arena.push_local(LocalDecl {
                name: Some(name),
                ty: lhs_ty,
                mutable: false,
                span,
            });
            let let_stmt = Stmt::Let {
                pat: arena.push_pattern(Pattern::Binding(selector)),
                ty: lhs_ty,
                value: Some(lhs),
            };
            this.push_stmt_to_sink(arena, let_stmt);
            let bound = Expr {
                kind: ExprKind::Local(selector),
                ty: lhs_ty,
                span,
            };
            let tested = arena.push_expr(bound.clone());
            let cond = this.lowered_condition_expression(tested, span, arena)?;
            let truth = smelt_hir::TypedAnswer::new(tested, smelt_hir::ValueQuestion::Truth);
            arena.note_typed_answer(cond, truth.bound_to(lhs));
            let selected = arena.push_expr(bound);
            let left =
                asserted.map_or(selected, |expr| Self::asserted_again(expr, selected, arena));
            let (then_expr, else_expr) = if logical.operator == LogicalOperator::And {
                (rhs, left)
            } else {
                (left, rhs)
            };
            Ok(arena.push_expr(Expr {
                kind: ExprKind::Conditional {
                    cond,
                    then_expr,
                    else_expr,
                },
                ty,
                span,
            }))
        });
        // The only failure is a left operand without a truthiness test.
        Ok(answer.ok())
    }

    /// Lower `a && b` / `a || b` that is consumed only for its truthiness.
    ///
    /// A condition observes nothing but the truthiness of the operand
    /// [`Self::logical_operand_value_expression`] selects, and
    /// `truthy(a && b) == truthy(a) && truthy(b)` (likewise for `||`). Lowering
    /// the condition form straight to a boolean `BinOp` therefore keeps
    /// `if (a && b)` as a plain Rust `&&` instead of materializing a union value
    /// and then testing it — the value-yielding rule is only needed where the
    /// value escapes.
    ///
    /// Returns `None` when this is not a plain `&&`/`||`, or when either operand
    /// has no truthiness lowering, so the caller falls back to lowering the
    /// logical expression as a value and testing that.
    pub(in crate::lowering) fn logical_condition_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if logical.operator == LogicalOperator::Coalesce {
            return Ok(None);
        }
        // `(typeof X === 'object' && X) || ...` folds to the detected global
        // before either operand is lowered; its absent-alias operands (`&&
        // window` in a non-browser build) cannot be lowered at all, so the fold
        // has to run first here too.
        if let Some(expr) = self.global_detection_chain_expression(logical, body) {
            return self
                .lowered_condition_expression(
                    expr,
                    self.span(logical.span.start, logical.span.end),
                    body,
                )
                .map(Some);
        }
        if let Some(expr) = self.short_circuited_static_guard(logical, body) {
            return Ok(Some(expr));
        }
        let Ok(cond) = self.condition_expression(&logical.left, body) else {
            return Ok(None);
        };
        if let Some(expr) = Self::short_circuited_logical_operand(logical, cond, body) {
            return Ok(Some(expr));
        }
        // `x instanceof T && x.field` narrows `x` for the right operand exactly
        // as it does in the value form.
        let rhs_narrowing = if logical.operator == LogicalOperator::And {
            self.guard_narrowing(&logical.left, body)
        } else {
            None
        };
        let rhs = self.with_narrowing(rhs_narrowing, |this| this.expression(&logical.right, body));
        let Ok(rhs) = rhs else {
            return Ok(None);
        };
        // The condition observes the right operand's truthiness. An optional
        // operand (`x.flag?: boolean`) is tested here, absent being falsy: in
        // the boolean arm as it stands, the backend reads an `Option` at `bool`
        // as a narrowed unwrap and panicked ("absent after narrowing") for an
        // absent member. So is an asserted member that may be missing. Other
        // operands keep the backend's coercion at `bool`.
        let looked_at = self.inspected_value(body, rhs);
        let rhs = if looked_at != rhs
            || matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, rhs)),
                Some(Type::Optional(..))
            ) {
            self.lowered_condition_expression(rhs, self.expression_span(&logical.right), body)?
        } else {
            rhs
        };
        // A `Conditional`, not a boolean `BinOp`: MIR lowers the arms into
        // branches, so the right operand's own statements only run when the
        // left operand did not already decide the answer. A `BinOp` would hoist
        // them and evaluate both sides unconditionally, losing short-circuiting.
        let ty = self.ctx.krate.types.intern(Type::Bool);
        let identity = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(logical.operator == LogicalOperator::Or)),
            ty,
            span: self.expression_span(&logical.left),
        });
        let (then_expr, else_expr) = if logical.operator == LogicalOperator::And {
            (rhs, identity)
        } else {
            (identity, rhs)
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            },
            ty,
            span: self.span(logical.span.start, logical.span.end),
        })))
    }

    /// Lower the `guard && numeric` of `(guard && numeric) || fallback`.
    ///
    /// JavaScript answers the falsy guard or the number, and `||` then replaces
    /// every falsy one, so which falsy value the guard was is never seen: zero
    /// stands for it and the operand is a plain number.
    pub(in crate::lowering) fn logical_and_numeric_value_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if logical.operator != LogicalOperator::And {
            return Ok(None);
        }
        let rhs = self.expression(&logical.right, body)?;
        let rhs_ty = Self::expr_ty(body, rhs);
        if !self.is_numeric_like_type(rhs_ty) {
            return Ok(None);
        }
        let cond = self.condition_expression(&logical.left, body)?;
        let zero = body.push_expr(Expr {
            kind: match self.ctx.krate.types.get(rhs_ty) {
                Some(Type::Int) => ExprKind::Literal(Literal::Int(0)),
                _ => ExprKind::Literal(Literal::Float(0.0)),
            },
            ty: rhs_ty,
            span: self.span(logical.left.span().start, logical.left.span().end),
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: rhs,
                else_expr: zero,
            },
            ty: rhs_ty,
            span: self.span(logical.span.start, logical.span.end),
        })))
    }

    /// Lower JavaScript `left || right` fallback expressions for optional values.
    ///
    /// Date-fns uses this for locale-width defaults. For optional left operands
    /// Smelt preserves the runtime value fallback with the same optional
    /// coalescing HIR shape used by `??`.
    pub(in crate::lowering) fn logical_or_fallback_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if logical.operator != LogicalOperator::Or {
            return Ok(None);
        }
        if let Expression::LogicalExpression(left_logical) = peel(&logical.left, Wrappers::Parens)
            && let Some(value) =
                self.logical_and_value_fallback_expression(logical, left_logical, body)?
        {
            return Ok(Some(value));
        }
        if let Expression::LogicalExpression(left_logical) = peel(&logical.left, Wrappers::Parens)
            && let Some(value) = self.logical_and_numeric_value_expression(left_logical, body)?
        {
            let value_ty = Self::expr_ty(body, value);
            if let Some(expr) =
                self.logical_or_numeric_fallback_expression(logical, body, value, value_ty)?
            {
                return Ok(Some(expr));
            }
        }
        let optional = self.expression(&logical.left, body)?;
        if let Some(expr) = self.selection_from_claim(logical, optional, body)? {
            return Ok(Some(expr));
        }
        let optional = self.asserted_read_or_absent(optional, body);
        self.unset_read_as_optional(optional, body);
        let optional_ty = Self::expr_ty(body, optional);
        if self.ctx.krate.types.get(optional_ty) == Some(&Type::Unknown)
            || self.type_contains_unknown(optional_ty)
        {
            let optional_receiver = self.optionalize_index_receiver(optional, body);
            let optional_receiver_ty = Self::expr_ty(body, optional_receiver);
            if self.is_nullishable_type(optional_receiver_ty) {
                let fallback =
                    self.expression_with_hint(&logical.right, body, Some(optional_receiver_ty))?;
                let span = self.span(logical.span.start, logical.span.end);
                // not a new erasure: the operand already contains unknown
                let ty = self.unknown_type(NotNewErasure::ErasedUpstream);
                // `||` is a TRUTHINESS test. A presence test (`??`) agrees with
                // it only when every present value is truthy, which an erased
                // value does not promise: `'' || x`, `0 || x` and `false || x`
                // select `x`. Hono's pretty-json reads `?pretty` (the query
                // value `''`) through `force || query(q) || query(q) === ''`
                // and kept the `''`, so the middleware never pretty-printed.
                let always_truthy =
                    self.non_nullish_type(optional_receiver_ty)
                        .is_some_and(|present| {
                            !self.type_contains_unknown(present)
                                && self.type_is_constantly_truthy(present)
                        });
                let kind = if always_truthy {
                    ExprKind::OptionalCoalesce {
                        optional: optional_receiver,
                        fallback,
                    }
                } else {
                    ExprKind::Conditional {
                        cond: self.lowered_condition_expression(optional_receiver, span, body)?,
                        then_expr: optional_receiver,
                        else_expr: fallback,
                    }
                };
                return Ok(Some(body.push_expr(Expr { kind, ty, span })));
            }
        }
        if !self.is_nullishable_type(optional_ty) {
            if let Some(expr) =
                self.logical_or_unknown_fallback_expression(logical, body, optional, optional_ty)?
            {
                return Ok(Some(expr));
            }
            if let Some(expr) =
                self.logical_or_numeric_fallback_expression(logical, body, optional, optional_ty)?
            {
                return Ok(Some(expr));
            }
            if let Some(expr) =
                self.logical_or_object_fallback_expression(logical, body, optional, optional_ty)?
            {
                return Ok(Some(expr));
            }
            if let Some(expr) =
                self.logical_or_string_fallback_expression(logical, body, optional, optional_ty)?
            {
                return Ok(Some(expr));
            }
            if let Some(expr) =
                self.logical_or_list_fallback_expression(logical, body, optional, optional_ty)?
            {
                return Ok(Some(expr));
            }
            return Ok(None);
        }
        let Some(ty) = self.non_nullish_type(optional_ty) else {
            if matches!(logical.left, Expression::ChainExpression(_)) {
                return self.expression(&logical.right, body).map(Some);
            }
            return Ok(None);
        };
        if matches!(self.ctx.krate.types.get(ty), Some(Type::Function(_))) {
            let hint = self
                .iterable_thunk_iterator(ty)
                .and_then(|_| self.hint_beside(&logical.right, ty));
            let fallback = self.expression_with_hint(&logical.right, body, hint)?;
            let iterable = if Self::expr_ty(body, fallback) == ty && hint.is_some() {
                Some(fallback)
            } else {
                self.iterable_beside(fallback, ty, body)?
            };
            if let Some(iterable) = iterable {
                // An iterable is an object, so it is present exactly when truthy.
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::OptionalCoalesce {
                        optional,
                        fallback: iterable,
                    },
                    ty,
                    span: self.span(logical.span.start, logical.span.end),
                })));
            }
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::OptionalCoalesce { optional, fallback },
                ty: self.erase_with(ErasureReason::DynamicOperator, "|| over function"),
                span: self.span(logical.span.start, logical.span.end),
            })));
        }
        let mut fallback =
            match self.match_or_array_fallback_expression(logical, body, optional, ty)? {
                MatchArrayFallback::Selected(expr) => return Ok(Some(expr)),
                MatchArrayFallback::NotArray(fallback) => fallback,
                MatchArrayFallback::NotMatch => {
                    let hint = self.hint_beside(&logical.right, ty);
                    self.expression_with_hint(&logical.right, body, hint)?
                }
            };
        let fallback_ty = Self::expr_ty(body, fallback);
        // `||` is a TRUTHINESS test, and `OptionalCoalesce` below is a
        // PRESENCE test: the two agree only when every present value is truthy
        // (objects). A present `''`, `0`, `NaN` or `false` is falsy, so for a
        // primitive left operand (`pattern[2] || LABEL`, `opts.port || 80`)
        // the fallback is taken for those too. `optional` is one HIR value,
        // evaluated once and read by both the test and the selected arm.
        let selected_ty = self.admitting_absences_of(ty, fallback_ty);
        let strings = self.string_join(ty, fallback_ty, logical.span);
        if matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::String | Type::Float | Type::Int | Type::Bool)
        ) && (fallback_ty == ty || selected_ty == fallback_ty || strings.is_some())
        {
            let span = self.span(logical.span.start, logical.span.end);
            let cond = self.lowered_condition_expression(optional, span, body)?;
            let present = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: optional },
                ty,
                span,
            });
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Conditional {
                    cond,
                    then_expr: present,
                    else_expr: fallback,
                },
                ty: strings.unwrap_or(selected_ty),
                span,
            })));
        }
        let present_ty = ty;
        let ty = if fallback_ty == ty {
            ty
        } else if matches!(
            self.ctx.krate.types.get(fallback_ty),
            Some(Type::Optional(inner, _)) if *inner == ty
        ) && !self.type_contains_unknown(ty)
            && self.type_is_always_truthy_object_surface(ty)
        {
            // `record[a] || record[b]` over object values: every present object
            // is truthy, so `||` is presence-coalescing and the result is
            // absent exactly when both operands are. The precise type is the
            // fallback's own `Optional<X>`, not an erased value.
            fallback_ty
        } else if let Some(strings) = strings {
            strings
        } else if self.ctx.krate.types.get(ty) == Some(&Type::Unknown)
            || self.ctx.krate.types.get(fallback_ty) == Some(&Type::Unknown)
            || self.type_contains_unknown(ty)
            || self.type_contains_unknown(fallback_ty)
        {
            // An operand already holds `unknown`; a concrete other operand is
            // erased here, and recorded as such.
            self.erased_join(&[ty, fallback_ty])
        } else if let Some(seen) = self.record_seen_as(fallback, ty, logical.right.span(), body) {
            fallback = seen;
            Self::expr_ty(body, seen)
        } else if let Some(joined) = self.object_join(ty, fallback_ty) {
            joined
        } else if self.is_structural_object_surface(ty) {
            // Object values are always truthy in JavaScript; keep the selected
            // runtime value when their fallback widens the expression surface.
            self.erase_with(ErasureReason::DynamicOperator, "|| over object")
        } else if matches!(self.ctx.krate.types.get(ty), Some(Type::Union(_))) {
            // A union left operand (`Pattern | null`, `Pattern` itself a union
            // of a tuple and a string literal) keeps EVERY arm it can yield:
            // the result is the left's present arms plus the fallback's. It
            // was typed `string` because one arm is string-compatible, which
            // stringified the tuple arm (Hono's trie-router `insert`).
            let mut arms = self.flatten_union_member_types(ty);
            for arm in self.flatten_union_member_types(fallback_ty) {
                if !arms.contains(&arm) {
                    arms.push(arm);
                }
            }
            self.union_of_types_or_unknown(arms)
        } else if self.is_string_compatible_type(ty) && self.is_string_compatible_type(fallback_ty)
        {
            self.either_type(ty, fallback_ty)
        } else {
            return Ok(None);
        };
        let span = self.span(logical.span.start, logical.span.end);
        // As above: a presence test is `||` only when every present value is
        // truthy. A union with a primitive arm (`boolean | string`, Hono's
        // pretty-json `force || query(q)`) or an erased value can be present
        // and falsy, so the selection tests truthiness, reading the one
        // evaluation of `optional`.
        if self.type_contains_unknown(present_ty) || !self.type_is_constantly_truthy(present_ty) {
            let cond = self.lowered_condition_expression(optional, span, body)?;
            let present = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: optional },
                ty: present_ty,
                span,
            });
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Conditional {
                    cond,
                    then_expr: present,
                    else_expr: fallback,
                },
                ty,
                span,
            })));
        }
        let left = if smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty).0
            == present_ty
        {
            // As for `??`: room for an absence only the fallback has.
            self.left_seen_beside(optional, ty, span, body)
        } else {
            optional
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce {
                optional: left,
                fallback,
            },
            ty,
            span,
        })))
    }

    /// Lower `match || [..]` / `match ?? [..]`: an optional regex match whose
    /// fallback is an array.
    ///
    /// `(s.match(re) || []).map(..)` is the idiomatic "matches or nothing"
    /// spelling. Both operands are arrays, so the result is the match's array
    /// view (see [`Self::match_array_view`]) when present and the fallback
    /// list otherwise — typed `(string | undefined)[]` rather than joined into
    /// an erased value. A present match is an object and so always truthy,
    /// which is why `||` agrees with `??` here: both are presence-coalescing
    /// (`OptionalCoalesce`).
    ///
    /// `present_ty` is the left operand's non-nullish type. Answers
    /// [`MatchArrayFallback::NotMatch`] (fallback not lowered) when it is not
    /// the match class, and [`MatchArrayFallback::NotArray`] with the lowered
    /// fallback when that is not a list, so the caller's general join goes on
    /// without lowering the right operand twice.
    fn match_or_array_fallback_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        optional: smelt_hir::ExprId,
        present_ty: smelt_hir::TypeId,
    ) -> Result<MatchArrayFallback, SmeltError> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(present_ty) else {
            return Ok(MatchArrayFallback::NotMatch);
        };
        if self.match_stdlib_class(*name) != Some(smelt_stdlib::StdlibClass::Match) {
            return Ok(MatchArrayFallback::NotMatch);
        }
        let view_ty = self.match_array_view_type();
        let fallback = self.expression_with_hint(&logical.right, body, Some(view_ty))?;
        let fallback_ty = Self::expr_ty(body, fallback);
        if !matches!(self.ctx.krate.types.get(fallback_ty), Some(Type::List(_))) {
            return Ok(MatchArrayFallback::NotArray(fallback));
        }
        let span = self.span(logical.span.start, logical.span.end);
        let fallback = if fallback_ty == view_ty {
            fallback
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: fallback },
                ty: view_ty,
                span: self.span(logical.right.span().start, logical.right.span().end),
            })
        };
        let optional_view_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Optional(view_ty, smelt_hir::Absence::Undefined));
        let optional = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: optional },
            ty: optional_view_ty,
            span: self.span(logical.left.span().start, logical.left.span().end),
        });
        Ok(MatchArrayFallback::Selected(body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce { optional, fallback },
            ty: view_ty,
            span,
        })))
    }

    /// Lower JavaScript `left || right` for object-like values without string coercion.
    ///
    /// Some type aliases that include `null` are represented as object surfaces
    /// after TypeScript lowering. JavaScript still returns the selected operand
    /// for `||`, so object-like operands must branch on runtime truthiness before
    /// the string fallback path can treat classes as string-compatible values.
    pub(in crate::lowering) fn logical_or_object_fallback_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        value: smelt_hir::ExprId,
        value_ty: smelt_hir::TypeId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.is_structural_object_surface(value_ty) {
            return Ok(None);
        }
        let hint = self.hint_beside(&logical.right, value_ty);
        let fallback = self.expression_with_hint(&logical.right, body, hint)?;
        let fallback_ty = Self::expr_ty(body, fallback);
        if !self.is_structural_object_surface(fallback_ty) {
            return Ok(None);
        }
        let fallback = self
            .record_seen_as(fallback, value_ty, logical.right.span(), body)
            .unwrap_or(fallback);
        let joined = self.object_join(value_ty, fallback_ty);
        let ty = joined
            .unwrap_or_else(|| self.erase_with(ErasureReason::DynamicOperator, "|| over objects"));
        let cond = body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand: value,
            },
            ty: self.ctx.krate.types.intern(Type::Bool),
            span: self.span(logical.left.span().start, logical.left.span().end),
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: value,
                else_expr: fallback,
            },
            ty,
            span: self.span(logical.span.start, logical.span.end),
        })))
    }

    /// Lower JavaScript `left || right` for erased values without losing the selected operand.
    ///
    /// Dynamic interop and imported structural callbacks can surface as
    /// `unknown` even when the source expression returns an object-like value.
    /// JavaScript `||` returns one of the original operands, so erased values
    /// must branch on runtime truthiness instead of being coerced through a
    /// string or boolean fallback representation.
    pub(in crate::lowering) fn logical_or_unknown_fallback_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        value: smelt_hir::ExprId,
        value_ty: smelt_hir::TypeId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.type_contains_unknown(value_ty) {
            return Ok(None);
        }
        // not a new erasure: the left operand already contains unknown
        let unknown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        let fallback = self.expression_with_hint(&logical.right, body, Some(unknown_ty))?;
        let fallback_ty = Self::expr_ty(body, fallback);
        if !self.type_contains_unknown(fallback_ty) {
            return Ok(None);
        }
        let cond = body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand: value,
            },
            ty: self.ctx.krate.types.intern(Type::Bool),
            span: self.span(logical.left.span().start, logical.left.span().end),
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: value,
                else_expr: fallback,
            },
            ty: unknown_ty,
            span: self.span(logical.span.start, logical.span.end),
        })))
    }

    /// Whether `expression` is a name, `this`, a literal, or a chain of stored
    /// properties of those (`a.b`, `a?.[k]`): written twice, it reads the same
    /// value twice.
    ///
    /// A property some module answers with a getter is not one, whatever its
    /// receiver: which class stands behind an interface is only settled once
    /// every module is lowered, so the name decides
    /// (`HirCtx::declared_getter_names`). [`Self::read_may_run_code`] has the
    /// half the receivers' types decide.
    pub(in crate::lowering) fn is_plain_read(&self, expression: &Expression<'_>) -> bool {
        let stored = |name: &str| !self.ctx.declared_getter_names.contains(name);
        let is_plain_member = |member: &MemberExpression<'_>| {
            self.is_plain_read(member.object())
                && match member {
                    MemberExpression::ComputedMemberExpression(computed) => {
                        self.is_plain_read(&computed.expression)
                            && member
                                .static_property_name()
                                .is_none_or(|name| stored(&js_str_text(name)))
                    }
                    MemberExpression::StaticMemberExpression(field) => {
                        stored(field.property.name.as_str())
                    }
                    MemberExpression::PrivateFieldExpression(private) => {
                        stored(&format!("#{}", private.field.name))
                    }
                }
        };
        match peel(expression, Wrappers::Transparent) {
            Expression::Identifier(_)
            | Expression::ThisExpression(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_) => true,
            Expression::ChainExpression(chain) => chain
                .expression
                .as_member_expression()
                .is_some_and(is_plain_member),
            other => other.as_member_expression().is_some_and(is_plain_member),
        }
    }

    /// Whether evaluating the lowered read `value` can run source code: a step
    /// of it calls (a static getter does), or reads a member of a value held
    /// erased, which can carry a getter or be a proxy.
    pub(in crate::lowering) fn read_may_run_code(
        &self,
        value: smelt_hir::ExprId,
        body: &Body,
    ) -> bool {
        let Some(expr) = body.expr_at(value) else {
            return false;
        };
        let kind = &expr.kind;
        let runs = match kind {
            ExprKind::Field { receiver, .. } | ExprKind::OptionalField { receiver, .. } => {
                self.member_read_may_run_code(Self::expr_ty(body, *receiver), true)
            }
            ExprKind::Index {
                receiver, index, ..
            }
            | ExprKind::OptionalIndex {
                receiver, index, ..
            } => {
                let named = body
                    .expr_at(*index)
                    .is_some_and(|key| matches!(key.kind, ExprKind::Literal(_)));
                self.member_read_may_run_code(Self::expr_ty(body, *receiver), named)
            }
            _ => kind.runs_code_or_stores(),
        };
        runs || kind
            .child_exprs()
            .into_iter()
            .any(|child| self.read_may_run_code(child, body))
    }

    /// Whether a member read of a `receiver` can run a getter or a proxy trap
    /// for what the receiver's type is: erased, a record of erased values
    /// (where an object literal stores its `get`), or, when the key is not
    /// `named` in the source, an object that may have a getter at it.
    fn member_read_may_run_code(&self, receiver: smelt_hir::TypeId, named: bool) -> bool {
        let types = &self.ctx.krate.types;
        match types.get(receiver) {
            Some(Type::Unknown | Type::TypeParam { .. }) => true,
            Some(Type::Optional(inner, _)) => self.member_read_may_run_code(*inner, named),
            Some(Type::Dict(_, value)) => self.type_contains_unknown(*value),
            Some(Type::Union(arms)) => arms
                .iter()
                .any(|arm| self.member_read_may_run_code(*arm, named)),
            Some(Type::Class { .. }) => !named,
            _ => false,
        }
    }

    /// Lower JavaScript `(guard && value) || fallback` as a value fallback.
    ///
    /// The normal logical lowering produces booleans because `&&`/`||` are also
    /// used in conditions. In value positions, JavaScript preserves the selected
    /// operand. This shape appears in option-bag and locale lookup code where a
    /// guarded member access falls back to another member with the same value
    /// type.
    ///
    /// `value` is read by the truthiness test and by the selected arm. A name
    /// or a stored field is written in both; anything else (a call, an update,
    /// a getter, a read a proxy can answer) must run once, so `guard ? value : undefined` is the one HIR value both
    /// read. Two booleans need no selection: the boolean `||` yields the same.
    pub(in crate::lowering) fn logical_and_value_fallback_expression(
        &mut self,
        outer: &oxc::ast::ast::LogicalExpression<'_>,
        left: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if left.operator != LogicalOperator::And {
            return Ok(None);
        }
        let value = self.expression(&left.right, body)?;
        let value_ty = Self::expr_ty(body, value);
        if self.is_numeric_like_type(value_ty) {
            return Ok(None);
        }
        let fallback = self.expression_with_hint(&outer.right, body, Some(value_ty))?;
        let fallback_ty = Self::expr_ty(body, fallback);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        if value_ty == bool_ty && fallback_ty == bool_ty {
            return Ok(None);
        }
        let Some(result_ty) = self.logical_fallback_result_type(value_ty, fallback_ty, outer.span)
        else {
            return Ok(None);
        };
        let span = self.span(outer.span.start, outer.span.end);
        let (cond, then_expr) =
            if self.is_plain_read(&left.right) && !self.read_may_run_code(value, body) {
                (self.condition_expression(&outer.left, body)?, value)
            } else {
                // The test looks at the value, so an asserted member may be missing.
                let looked_at = self.asserted_read_or_absent(value, body);
                let guarded = self.guarded_value(left, looked_at, body)?;
                let cond = self.lowered_condition_expression(guarded, span, body)?;
                let present = if Self::expr_ty(body, guarded) == value_ty {
                    guarded
                } else {
                    body.push_expr(Expr {
                        kind: ExprKind::TypeAssert { value: guarded },
                        ty: value_ty,
                        span,
                    })
                };
                (cond, present)
            };
        // The arm of a union the selected value enters is the one it has when
        // present, which the test just proved it is.
        let then_expr = if let Some(present_ty) = self.non_nullish_type(value_ty)
            && present_ty != value_ty
            && matches!(self.ctx.krate.types.get(result_ty), Some(Type::Union(_)))
        {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: then_expr },
                ty: present_ty,
                span,
            })
        } else {
            then_expr
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr,
                else_expr: fallback,
            },
            ty: result_ty,
            span,
        })))
    }

    /// `guard ? value : undefined` for `guard && value`, `value` being its
    /// lowered right operand.
    fn guarded_value(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value_ty = Self::expr_ty(body, value);
        let ty = if self.ctx.krate.types.get(value_ty) == Some(&Type::Unknown) {
            value_ty
        } else {
            let (base, _, null) =
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, value_ty);
            smelt_hir::type_normalize::rebuild_optional(&mut self.ctx.krate.types, base, true, null)
        };
        let span = self.span(logical.span.start, logical.span.end);
        let cond = self.condition_expression(&logical.left, body)?;
        let absent = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Undefined),
            ty,
            span,
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: value,
                else_expr: absent,
            },
            ty,
            span,
        }))
    }

    /// Return the common value type for JavaScript logical fallback operands.
    pub(in crate::lowering) fn logical_fallback_result_type(
        &mut self,
        value_ty: smelt_hir::TypeId,
        fallback_ty: smelt_hir::TypeId,
        span: oxc::span::Span,
    ) -> Option<smelt_hir::TypeId> {
        if value_ty == fallback_ty {
            return Some(value_ty);
        }
        if let Some(strings) = self.string_join(value_ty, fallback_ty, span) {
            return Some(strings);
        }
        if self.type_contains_unknown(value_ty) || self.type_contains_unknown(fallback_ty) {
            // An operand already holds `unknown`; a concrete other operand is
            // erased here, and recorded as such.
            return Some(self.erased_join(&[value_ty, fallback_ty]));
        }
        match (
            self.ctx.krate.types.get(value_ty),
            self.ctx.krate.types.get(fallback_ty),
        ) {
            (Some(Type::Optional(value, _)), _) if *value == fallback_ty => Some(fallback_ty),
            (_, Some(Type::Optional(fallback, _))) if value_ty == *fallback => Some(fallback_ty),
            _ if self.is_string_compatible_type(value_ty)
                && self.is_string_compatible_type(fallback_ty) =>
            {
                // The selected value is truthy, so its own absence is not one
                // the join answers.
                let present_ty = self.non_nullish_type(value_ty)?;
                Some(self.either_type(present_ty, fallback_ty))
            }
            _ => None,
        }
    }

    /// `ty` with the absences `fallback_ty` admits: the type of `left || right`
    /// for a truthy `left` of type `ty`, which is absent when `right` is.
    pub(in crate::lowering) fn admitting_absences_of(
        &mut self,
        ty: smelt_hir::TypeId,
        fallback_ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let (_, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, fallback_ty);
        smelt_hir::type_normalize::rebuild_optional(&mut self.ctx.krate.types, ty, undefined, null)
    }

    /// Lower numeric JavaScript `left || right` value fallback expressions.
    ///
    /// Date-fns uses `numeric % 7 || 7` to replace zero with a default value.
    /// Lowering this as boolean `||` loses the numeric result type, so Smelt
    /// models the expression as `left != 0 ? left : right` for numeric operands.
    pub(in crate::lowering) fn logical_or_numeric_fallback_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        value: smelt_hir::ExprId,
        value_ty: smelt_hir::TypeId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.is_numeric_like_type(value_ty) {
            return Ok(None);
        }
        let fallback = self.expression_with_hint(&logical.right, body, Some(value_ty))?;
        let fallback_ty = Self::expr_ty(body, fallback);
        let (present_fallback_ty, ..) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, fallback_ty);
        if !self.numeric_type_compatible(value_ty, present_fallback_ty) {
            return Ok(None);
        }
        let ty = self.admitting_absences_of(value_ty, fallback_ty);
        let span = self.span(logical.span.start, logical.span.end);
        let cond = self.number_truthiness(value, value_ty, span, body);
        body.note_typed_answer(
            cond,
            smelt_hir::TypedAnswer::new(value, smelt_hir::ValueQuestion::Truth),
        );
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: value,
                else_expr: fallback,
            },
            ty,
            span: self.span(logical.span.start, logical.span.end),
        })))
    }

    /// Lower JavaScript `left || right` fallback expressions selected by string truthiness.
    ///
    /// A numeric fallback remains an erased selected value because expressions
    /// such as `+(parts[index] || 0)` numerically coerce either branch after
    /// selection. Emitting a boolean result would discard the string value.
    pub(in crate::lowering) fn logical_or_string_fallback_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        value: smelt_hir::ExprId,
        value_ty: smelt_hir::TypeId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // An erased value, a class, or a union that merely HAS a string arm
        // (`Pattern | null`, where `Pattern = [..] | '*'`) can hold something
        // else than a string; lowering it here typed the whole `||` as `string`
        // and stringified the array to "[object Object]" (Hono's trie-router
        // `insert`). Those take the general value-preserving path, except an
        // erased value the checker knows the `||` makes a string.
        let only_strings = self.holds_only_strings(value_ty);
        if !only_strings {
            if self.ctx.krate.types.get(value_ty) != Some(&Type::Unknown) {
                return Ok(None);
            }
            let string_ty = self.ctx.krate.types.intern(Type::String);
            if self.checker_type_of(logical.span, string_ty).is_none() {
                return Ok(None);
            }
        }
        let fallback = self.expression_with_hint(&logical.right, body, Some(value_ty))?;
        let fallback_ty = Self::expr_ty(body, fallback);
        let result_ty = if let Some(strings) = self.string_join(value_ty, fallback_ty, logical.span)
        {
            strings
        } else if self.is_numeric_like_type(fallback_ty) {
            self.erase_with(ErasureReason::DynamicOperator, "string || number")
        } else {
            return Ok(None);
        };
        let span = self.span(logical.span.start, logical.span.end);
        let cond = if only_strings {
            let string_ty = self.ctx.krate.types.intern(Type::String);
            let empty = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(String::new())),
                ty: string_ty,
                span,
            });
            let filled = body.push_expr(Expr {
                kind: ExprKind::BinOp {
                    op: BinOp::NotEq,
                    lhs: value,
                    rhs: empty,
                },
                ty: self.ctx.krate.types.intern(Type::Bool),
                span,
            });
            body.note_typed_answer(
                filled,
                smelt_hir::TypedAnswer::new(value, smelt_hir::ValueQuestion::Truth),
            );
            filled
        } else {
            // The erased value can be absent, which `!= ""` calls truthy.
            self.lowered_condition_expression(value, span, body)?
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: value,
                else_expr: fallback,
            },
            ty: result_ty,
            span: self.span(logical.span.start, logical.span.end),
        })))
    }

    /// Lower JavaScript `left || []` fallback expressions for array values.
    pub(in crate::lowering) fn logical_or_list_fallback_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        value: smelt_hir::ExprId,
        value_ty: smelt_hir::TypeId,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(item_ty) = self.list_fallback_item_ty(value_ty) else {
            return Ok(None);
        };
        let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        let fallback = self.expression_with_hint(&logical.right, body, Some(list_ty))?;
        if !Self::is_empty_list_expr(body, fallback) && Self::expr_ty(body, fallback) != list_ty {
            return Ok(None);
        }
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce {
                optional: value,
                fallback,
            },
            ty: list_ty,
            span: self.span(logical.span.start, logical.span.end),
        })))
    }

    /// Return the item type for a value that can participate in an array fallback.
    pub(in crate::lowering) fn list_fallback_item_ty(
        &mut self,
        value_ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        match self.ctx.krate.types.get(value_ty).cloned() {
            Some(Type::List(item_ty)) => Some(item_ty),
            Some(Type::Optional(inner_ty, _)) => self.list_fallback_item_ty(inner_ty),
            Some(Type::Union(items)) => items
                .into_iter()
                .find_map(|item| self.list_fallback_item_ty(item)),
            _ => None,
        }
    }

    /// Lower TypeScript nullish coalescing while preserving falsey values.
    pub(in crate::lowering) fn nullish_coalesce_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let optional = self.expression(&logical.left, body)?;
        if let Some(expr) = self.selection_from_claim(logical, optional, body)? {
            return Ok(expr);
        }
        let optional = self.asserted_read_or_absent(optional, body);
        let mut optional = self.record_entry_with_default(optional, body);
        let optional_ty = Self::expr_ty(body, optional);
        let Some(ty) = self.non_nullish_type(optional_ty) else {
            if self
                .ctx
                .krate
                .types
                .get(optional_ty)
                .is_some_and(Type::is_bare_absent)
            {
                let evaluates = body.expr_at(optional).is_some_and(|left| {
                    !matches!(left.kind, ExprKind::Literal(_) | ExprKind::Local(_))
                });
                if !evaluates {
                    return self.expression(&logical.right, body);
                }
                // The fallback is always the answer, but the left side still runs
                // first: `log(null) ?? 1`.
                let span = self.span(logical.span.start, logical.span.end);
                return self.lower_in_place(body, span, |this, body| {
                    this.push_stmt_to_sink(body, Stmt::Expr(optional));
                    this.expression(&logical.right, body)
                });
            }
            return Ok(optional);
        };
        // As in `conditional_expression`: `cursor ?? { x: 1.5 }`.
        let number_view = type_hint.filter(|hint| self.int32_narrower_than(ty, *hint));
        let right_hint = match &logical.right {
            Expression::LogicalExpression(right_logical)
                if right_logical.operator == LogicalOperator::Coalesce =>
            {
                type_hint
            }
            _ if number_view.is_some() => number_view,
            right => self.hint_beside(right, ty),
        };
        let mut fallback =
            match self.match_or_array_fallback_expression(logical, body, optional, ty)? {
                MatchArrayFallback::Selected(expr) => return Ok(expr),
                MatchArrayFallback::NotArray(fallback) => fallback,
                MatchArrayFallback::NotMatch => {
                    self.expression_with_hint(&logical.right, body, right_hint)?
                }
            };
        if let Some(iterable) = self.iterable_beside(fallback, ty, body)? {
            fallback = iterable;
        }
        let fallback_ty = Self::expr_ty(body, fallback);
        let joined = number_view
            .and_then(|view| {
                let present = self.non_nullish_type(view).unwrap_or(view);
                self.view_holding(present, fallback_ty)
            })
            .or_else(|| self.absent_fallback_join(ty, fallback_ty));
        let ty = if let Some(joined) = joined {
            // Both sides are seen at the joined type first: the generated code
            // gives a fallback the left side's type, which may be an int32 record
            // or have no room for an absence the left side does not have.
            let left_span = self.span(logical.left.span().start, logical.left.span().end);
            let right_span = self.span(logical.right.span().start, logical.right.span().end);
            optional = self.left_seen_beside(optional, joined, left_span, body);
            fallback = self.optional_seen_as(fallback, joined, right_span, body);
            joined
        } else if fallback_ty == ty || self.numeric_type_compatible(ty, fallback_ty) {
            ty
        } else if self.ctx.krate.types.get(ty) == Some(&Type::Unknown) {
            // This is a genuine dynamic boundary: the successful left operand
            // is source `unknown`, so a concrete fallback must enter its tagged
            // runtime surface through an explicit boundary adapter.
            fallback = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: fallback },
                ty,
                span: self.span(logical.right.span().start, logical.right.span().end),
            });
            ty
        } else if let Some(fallback_inner) = self.non_nullish_type(fallback_ty)
            && self.numeric_type_compatible(ty, fallback_inner)
        {
            smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, ty)
        } else if let Some(fallback_inner) = self.non_nullish_type(fallback_ty)
            && fallback_inner == ty
        {
            smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, ty)
        } else if let Some(seen) = self.record_seen_as(fallback, ty, logical.right.span(), body) {
            fallback = seen;
            Self::expr_ty(body, seen)
        } else if let Some(adapted) =
            self.instance_adapted_to(fallback, ty, logical.right.span(), body)
        {
            fallback = adapted;
            Self::expr_ty(body, adapted)
        } else if let Some(joined) = self.nullish_join(ty, fallback_ty, logical) {
            joined
        } else if matches!(self.ctx.krate.types.get(optional_ty), Some(Type::Optional(inner, _)) if *inner == ty)
            && self.erased_or_union_surface(fallback_ty)
        {
            smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, ty)
        } else if let Some(fallback_inner) = self.non_nullish_type(fallback_ty)
            && self.nullish_fallback_types_are_structurally_compatible(ty, fallback_inner)
        {
            fallback = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: fallback },
                ty: smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, ty),
                span: self.span(logical.right.span().start, logical.right.span().end),
            });
            smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, ty)
        } else if matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::TypeParam { .. } | Type::Mapped(_))
        ) && matches!(
            self.ctx.krate.types.get(fallback_ty),
            Some(Type::TypeParam { .. } | Type::Mapped(_))
        ) {
            type_hint.unwrap_or_else(|| {
                self.ctx
                    .krate
                    .types
                    .intern(Type::Union(vec![ty, fallback_ty]))
            })
        } else if matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::Union(items)) if items.contains(&fallback_ty)
        ) {
            // The fallback is already one arm of the value surface. Selecting
            // it does not narrow every successful left-hand value to that one
            // arm: `value ?? null` must retain the other union members.
            ty
        } else if self.nullish_fallback_matches_union_member(ty, fallback_ty) {
            ty
        } else if self.nullish_fallback_types_are_structurally_compatible(ty, fallback_ty) {
            fallback = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: fallback },
                ty,
                span: self.span(logical.right.span().start, logical.right.span().end),
            });
            ty
        } else if let Some(hint) = type_hint
            && !self.concrete_type_requires_never_value(hint)
        {
            // `a ?? b` is `NonNullable<typeof a> | typeof b`: it is nullish
            // exactly when the fallback is. A hint that cannot hold the
            // fallback's `undefined` (the other arm of an enclosing ternary,
            // `typeof arg === 'number' ? arg : (arg?.status ?? this.#status)`)
            // has to widen to its optional form, or the absent value is
            // converted to the hint's type — `undefined` became the `NaN`
            // status of every Hono `c.json(..)` without an explicit status.
            if self.is_nullable_value_type(fallback_ty) && !self.is_nullable_value_type(hint) {
                smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, hint)
            } else {
                hint
            }
        } else if self.is_declared_record_type(ty)
            && matches!(
                self.ctx.krate.types.get(fallback_ty),
                Some(Type::Bool | Type::Int | Type::Float | Type::String)
            )
        {
            // A RECORD on the left and a primitive fallback: TypeScript's
            // `NonNullable<typeof a> | typeof b` is a genuine two-arm union
            // (`server.address() ?? -1` is `AddressInfo | number`). The
            // class-surface branch below would assert the primitive INTO the
            // record type, a value no record can hold — the generated Rust
            // assigned an `f64` to an `AddressInfo` local (E0308). A record
            // declared by the program has concrete storage, so the union is a
            // concrete generated enum, not an erasure.
            self.ctx
                .krate
                .types
                .intern(Type::Union(vec![ty, fallback_ty]))
        } else if !self.erased_or_union_surface(ty)
            && !self.erased_or_union_surface(fallback_ty)
            && !self.concrete_type_requires_never_value(ty)
            && !self.concrete_type_requires_never_value(fallback_ty)
            && (self.type_assignable_to(fallback_ty, ty)
                || self.function_value_widens_to(fallback_ty, ty))
        {
            // `NonNullable<typeof a> | typeof b` REDUCES to the left arm when
            // the fallback is assignable to it, which is what TypeScript reports
            // for `options.shouldRetry ?? (() => true)`: a callback may ignore
            // trailing parameters, so `() => boolean` already inhabits
            // `(attempt: number) => boolean`. Interning the two-arm union
            // instead produced a generated union whose call site knew only the
            // declared arm, so selecting the fallback panicked with "union guard
            // selected an excluded member" at runtime. Both arms are concrete
            // here (the guards above), so the fallback enters the left arm
            // through the ordinary assertion adapter.
            fallback = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: fallback },
                ty,
                span: self.span(logical.right.span().start, logical.right.span().end),
            });
            ty
        } else if !self.erased_or_union_surface(ty)
            && !self.erased_or_union_surface(fallback_ty)
            && !self.concrete_type_requires_never_value(ty)
            && !self.concrete_type_requires_never_value(fallback_ty)
        {
            // TypeScript types `a ?? b` as `NonNullable<typeof a> | typeof b`.
            // When both arms are concrete and unrelated — `process.env.PORT ??
            // 3000` is `string | number` — the join is that union. Asserting the
            // fallback into the left arm's type instead would emit
            // `let port: String = 3000.0;`, which is the left arm's type carrying
            // the right arm's value. Erased/`never` surfaces keep the existing
            // boundary-adapter behaviour above and below this branch.
            self.ctx
                .krate
                .types
                .intern(Type::Union(vec![ty, fallback_ty]))
        } else if self.erased_or_union_surface(ty)
            || self.erased_or_union_surface(fallback_ty)
            || !self.concrete_type_requires_never_value(ty)
        {
            fallback = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: fallback },
                ty,
                span: self.span(logical.right.span().start, logical.right.span().end),
            });
            ty
        } else {
            return Err(SmeltError::unsupported(
                self.span(logical.span.start, logical.span.end),
                "nullish coalescing fallback must match the non-nullish value type",
            ));
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce { optional, fallback },
            ty,
            span: self.span(logical.span.start, logical.span.end),
        }))
    }

    /// The left side of `optional ?? fallback` seen as what the result `joined`
    /// holds when present, with room for every absence of the fallback. It keeps
    /// its own absences, which the fallback replaces either way.
    fn left_seen_beside(
        &mut self,
        optional: smelt_hir::ExprId,
        joined: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let types = &self.ctx.krate.types;
        let (_, undefined, null) =
            smelt_hir::type_normalize::peel_optional(types, Self::expr_ty(body, optional));
        let (present, both_undefined, both_null) =
            smelt_hir::type_normalize::peel_optional(types, joined);
        let types = &mut self.ctx.krate.types;
        if both_undefined && both_null && undefined != null {
            // As `undefined` first, the outer absence: a `null` would become a
            // present `null`, which not every kind of value tells from a value.
            let absent = smelt_hir::type_normalize::optional_of(types, present);
            let seen = self.optional_seen_as(optional, absent, span, body);
            return self.optional_seen_as(seen, joined, span, body);
        }
        let own = smelt_hir::type_normalize::rebuild_optional(types, present, undefined, null);
        self.optional_seen_as(optional, own, span, body)
    }

    /// `value` seen as `wanted`, where it has an absence of its own to carry over.
    /// A read that may miss (`list[i]`) stays as it is: `??` tests the read.
    fn optional_seen_as(
        &self,
        value: smelt_hir::ExprId,
        wanted: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        if ty == wanted || !matches!(self.ctx.krate.types.get(ty), Some(Type::Optional(..))) {
            return value;
        }
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty: wanted,
            span,
        })
    }

    /// Whether a value of type `ty`, its optional layers peeled, can still be
    /// `null`: a `null` itself, an erased value, and one of a type parameter,
    /// which a type argument can make either.
    pub(in crate::lowering) fn may_hold_null(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::None(smelt_hir::Absence::Null) | Type::Unknown | Type::TypeParam { .. }) => {
                true
            }
            Some(Type::Union(items)) => items.iter().any(|item| self.may_hold_null(*item)),
            _ => false,
        }
    }

    /// Whether a value of type `ty` can be `null`/`undefined` at run time: an
    /// optional, a union with a `None` arm, `None` itself, or an erased surface
    /// (which can hold anything).
    fn is_nullable_value_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Optional(..) | Type::None(_) | Type::Unknown) => true,
            Some(Type::Union(items)) => items.iter().any(|item| self.is_nullable_value_type(*item)),
            _ => false,
        }
    }

    /// Return whether a `??` fallback is covered by one member of the non-null union.
    pub(in crate::lowering) fn nullish_fallback_matches_union_member(
        &self,
        non_nullish_ty: smelt_hir::TypeId,
        fallback_ty: smelt_hir::TypeId,
    ) -> bool {
        let Some(Type::Union(items)) = self.ctx.krate.types.get(non_nullish_ty) else {
            return false;
        };
        items
            .iter()
            .copied()
            .any(|item| item == fallback_ty || self.numeric_type_compatible(item, fallback_ty))
    }

    /// Return whether `??` may treat the fallback as the optional side's object surface.
    ///
    /// TypeScript uses structural object compatibility, so date-fns can coalesce
    /// an optional `Locale` interface with a concrete exported locale object.
    /// Smelt keeps the optional side's type and inserts a typed assertion around
    /// the fallback expression when both sides are object-like surfaces.
    pub(in crate::lowering) fn nullish_fallback_types_are_structurally_compatible(
        &mut self,
        optional_inner: smelt_hir::TypeId,
        fallback_ty: smelt_hir::TypeId,
    ) -> bool {
        let fallback_ty = self.non_nullish_type(fallback_ty).unwrap_or(fallback_ty);
        self.is_structural_object_surface(optional_inner)
            && self.is_structural_object_surface(fallback_ty)
    }

    /// Return whether a type behaves as a structural object surface.
    pub(in crate::lowering) fn is_structural_object_surface(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(
                Type::Class { .. }
                | Type::Dict(_, _)
                | Type::TypeParam { .. }
                | Type::Mapped(_)
                | Type::Unknown,
            ) => true,
            Some(Type::Optional(item, _)) => self.is_structural_object_surface(*item),
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.is_structural_object_surface(item)),
            _ => false,
        }
    }

    /// Return the type left after removing TypeScript nullish values.
    pub(in crate::lowering) fn non_nullish_type(
        &mut self,
        ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        smelt_hir::type_normalize::non_nullish_type(&mut self.ctx.krate.types, ty)
    }

    /// Return whether `ty` still admits a TypeScript nullish value.
    ///
    /// Used to decide whether a source-level `!` has anything to narrow at a
    /// sink: an `Optional`, the bare `null` type, and a union carrying a `null`
    /// arm all accept the nullish value, so the assertion is purely type-level
    /// there. Checked structurally rather than by comparing
    /// [`Self::non_nullish_type`] against the input, because that helper also
    /// normalizes and so can report a difference for wholly non-nullish types.
    pub(in crate::lowering) fn type_admits_nullish(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Optional(..) | Type::None(_)) => true,
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.type_admits_nullish(item)),
            _ => false,
        }
    }
}
