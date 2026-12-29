//! Flow narrowing: the type a local holds inside a guarded branch.
//!
//! A guard is read off the condition of an `if`, a ternary or a `switch` arm, and
//! applied to the scope of that branch. This module owns the driver and the
//! nullish and truthiness guards; `typeof`, `instanceof` and shape guards live in
//! their own submodules.

mod instanceof_guards;
pub(in crate::lowering) mod joins;
mod member_guards;
mod typeof_guards;

use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{Expression, Statement};
use oxc::syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use smelt_hir::{Body, Type};
use std::collections::HashMap;

impl ModuleBuilder<'_> {
    /// Apply a local narrowing in the current lexical lowering context.
    pub(in crate::lowering) fn apply_narrowing(&mut self, name: String, target: smelt_hir::TypeId) {
        self.scope.apply_narrowing(name, target);
    }

    /// Return the active narrowed type for a source local, if any.
    pub(in crate::lowering) fn narrowed_type(&self, name: &str) -> Option<smelt_hir::TypeId> {
        self.scope.narrowed_type(name)
    }

    /// Discover local type facts proven by a boolean guard expression.
    pub(in crate::lowering) fn guard_narrowing(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<HashMap<String, smelt_hir::TypeId>> {
        let expression = expression.without_parentheses();
        let mut out = HashMap::new();
        if let Expression::LogicalExpression(logical) = expression
            && logical.operator == LogicalOperator::And
        {
            let left = self.guard_narrowing(&logical.left, body);
            let right = self.guard_narrowing(&logical.right, body);
            out = self.both_proven(left.unwrap_or_default(), right.unwrap_or_default(), body);
        } else if let Some((name, target)) = self.typeof_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.array_is_array_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.in_operator_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.property_equality_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.instanceof_local_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.null_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.optional_some_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.truthy_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.bare_discriminant_guard(expression, true, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.predicate_call_guard(expression, body) {
            out.insert(name, target);
        } else if let Expression::UnaryExpression(unary) = expression
            && unary.operator == UnaryOperator::LogicalNot
            && let Some(narrowing) = self.inverse_guard_narrowing(&unary.argument, body)
        {
            // `!guard` proves exactly what `guard` answering `false` proves, so
            // the then-branch of `if (!isRaw(r))` sees the members the guard's
            // inverse leaves behind.
            out.extend(narrowing);
        }
        (!out.is_empty()).then_some(out)
    }

    /// Discover local type facts proven after a guard exits early.
    pub(in crate::lowering) fn inverse_guard_narrowing(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<HashMap<String, smelt_hir::TypeId>> {
        let expression = expression.without_parentheses();
        let mut out = HashMap::new();
        if let Expression::LogicalExpression(logical) = expression
            && logical.operator == LogicalOperator::Or
        {
            let left = self.inverse_guard_narrowing(&logical.left, body);
            let right = self.inverse_guard_narrowing(&logical.right, body);
            out = self.both_proven(left.unwrap_or_default(), right.unwrap_or_default(), body);
        } else if let Some((name, target)) = self.optional_none_inverse_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.falsy_optional_object_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.in_operator_inverse_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.discriminant_inverse_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.typeof_inverse_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.instanceof_inverse_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.array_is_array_inverse_guard(expression, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.bare_discriminant_guard(expression, false, body) {
            out.insert(name, target);
        } else if let Some((name, target)) = self.predicate_call_inverse_guard(expression, body) {
            out.insert(name, target);
        } else if let Expression::UnaryExpression(unary) = expression
            && unary.operator == UnaryOperator::LogicalNot
            && let Some(narrowing) = self.guard_narrowing(&unary.argument, body)
        {
            out.extend(narrowing);
        }
        (!out.is_empty()).then_some(out)
    }

    /// What two tests prove together: for a local both name, the type the later
    /// one leaves, without what the earlier one ruled out. `c !== null &&
    /// typeof c === "object"` leaves no `null` in the union `c`, and after
    /// `Array.isArray(c) || typeof c === "string"` fails, `c` is neither.
    ///
    /// Each test is read against the type the local had before both, so what
    /// they leave together is what both leave. An erased value is no union: it
    /// carries what is known about it itself, and the later test's type stands.
    fn both_proven(
        &mut self,
        mut earlier: HashMap<String, smelt_hir::TypeId>,
        later: HashMap<String, smelt_hir::TypeId>,
        body: &Body,
    ) -> HashMap<String, smelt_hir::TypeId> {
        // In the order of the names: a new type takes the next number.
        let mut facts: Vec<_> = later.into_iter().collect();
        facts.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        for (name, ty) in facts {
            let proven = earlier.get(&name).copied().map_or(ty, |known| {
                let tested = self.narrowed_type(&name).or_else(|| {
                    let local = self.scope.lookup(&name)?;
                    Some(Self::local_ty(body, local))
                });
                self.left_by_both(ty, known, tested)
            });
            earlier.insert(name, proven);
        }
        earlier
    }

    /// The union `ty` without the absent values and the arms `known` does not
    /// admit, or the optional `ty` without the absent values; any other type as
    /// it is.
    ///
    /// `known` rules out an arm only when it is some of the arms of `tested`,
    /// the type both tests were made on. A test can also answer a type of its
    /// own (`x is Circle` on a `Shape` arm), which says nothing about the arm
    /// it stands for.
    fn left_by_both(
        &mut self,
        ty: smelt_hir::TypeId,
        known: smelt_hir::TypeId,
        tested: Option<smelt_hir::TypeId>,
    ) -> smelt_hir::TypeId {
        let (base, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let (admits_undefined, admits_null) = self.admitted_absences(known);
        let Some(Type::Union(arms)) = self.ctx.krate.types.get(base).cloned() else {
            // `x !== undefined && x !== null`: each test leaves the absence the
            // other rules out, also where the earlier one left more arms
            // (`x === null || typeof x === "function"` fails). An erased value
            // holds its own absence.
            let erased = matches!(self.ctx.krate.types.get(base), Some(Type::Unknown));
            return if !erased && self.present_arms(known).contains(&base) {
                smelt_hir::type_normalize::rebuild_optional(
                    &mut self.ctx.krate.types,
                    base,
                    undefined && admits_undefined,
                    null && admits_null,
                )
            } else {
                ty
            };
        };
        let kept = self.present_arms(known);
        let before = tested.map(|tested| self.present_arms(tested));
        let ruled_out = |arm: &smelt_hir::TypeId| {
            before.as_ref().is_some_and(|before| {
                before.contains(arm)
                    && !kept.contains(arm)
                    && kept.iter().all(|kept| before.contains(kept))
            })
        };
        let left = arms
            .into_iter()
            .filter(|arm| match self.ctx.krate.types.get(*arm) {
                Some(Type::None(smelt_hir::Absence::Undefined)) => admits_undefined,
                Some(Type::None(smelt_hir::Absence::Null)) => admits_null,
                _ => !ruled_out(arm),
            })
            .collect();
        let Some(narrowed) = self.intern_filtered_union(left) else {
            return ty;
        };
        smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            narrowed,
            undefined && admits_undefined,
            null && admits_null,
        )
    }

    /// The types of the present values `ty` admits: the arms of a union, or the
    /// one type an optional holds.
    fn present_arms(&self, ty: smelt_hir::TypeId) -> Vec<smelt_hir::TypeId> {
        let (base, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let arms = match self.ctx.krate.types.get(base) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![base],
        };
        arms.into_iter()
            .filter(|arm| !matches!(self.ctx.krate.types.get(*arm), Some(Type::None(_))))
            .collect()
    }

    /// `ty` without the absent values a failed nullish test rules out.
    ///
    /// `literal` is the value a strict `!==`/`===` compared with; `None` is a
    /// loose `!=`/`==`, which rules out both. A strict test against an
    /// absence the type does not admit rules out nothing, so the answer is
    /// `None`, no narrowing (`x !== undefined` on a `T | null`); the one
    /// exception is `x !== null` on a lone `undefined` tag, which also
    /// tags optionality the source did not spell and is tested by presence. `T | null | undefined` narrows one layer at a time:
    /// `!== undefined` leaves `T | null`, `!== null` leaves `T | undefined`.
    pub(in crate::lowering) fn narrow_out_absence(
        &mut self,
        ty: smelt_hir::TypeId,
        literal: Option<smelt_hir::Absence>,
    ) -> Option<smelt_hir::TypeId> {
        let (base, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let (keep_undefined, keep_null) = match literal {
            None => (false, false),
            Some(smelt_hir::Absence::Undefined) => (false, null),
            // A lone `undefined` tag does not rule `null` out (it is also
            // the tag of optionality the source did not spell), and `=== null`
            // tests its presence; see `absence_equality_expr` in codegen.
            // A type parameter can be `null` itself, so the test asks the value
            // and an `undefined` one fails it.
            Some(smelt_hir::Absence::Null | smelt_hir::Absence::Declined) => {
                (undefined && (null || self.holds_type_param(base)), false)
            }
        };
        if (keep_undefined, keep_null) == (undefined, null) {
            return None;
        }
        Some(smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            base,
            keep_undefined,
            keep_null,
        ))
    }

    /// Whether a value of `ty` is, or may be in an arm of a union, one of a type
    /// parameter.
    pub(in crate::lowering) fn holds_type_param(&self, ty: smelt_hir::TypeId) -> bool {
        let is_param = |id| matches!(self.ctx.krate.types.get(id), Some(Type::TypeParam { .. }));
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(arms)) => arms.iter().any(|arm| is_param(*arm)),
            _ => is_param(ty),
        }
    }

    /// `items` without the bare absent arms a nullish test rules out: both for
    /// a loose test or a truthiness test (`literal` `None`), and only the
    /// value a strict test names (`!== undefined` keeps a `null` arm,
    /// `!== null` keeps an `undefined` arm). `None` when nothing is removed
    /// or nothing remains.
    pub(in crate::lowering) fn union_without_absent_arms(
        &mut self,
        items: &[smelt_hir::TypeId],
        literal: Option<smelt_hir::Absence>,
    ) -> Option<smelt_hir::TypeId> {
        let remaining = items
            .iter()
            .copied()
            .filter(|item| match self.ctx.krate.types.get(*item) {
                Some(Type::None(absence)) => literal.is_some_and(|named| named != *absence),
                _ => true,
            })
            .collect::<Vec<_>>();
        match remaining.as_slice() {
            _ if remaining.len() == items.len() => None,
            [single] => Some(*single),
            [] => None,
            _ => Some(self.ctx.krate.types.intern(Type::Union(remaining))),
        }
    }

    /// Recognize `value !== undefined/null` guards.
    pub(in crate::lowering) fn optional_some_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if !matches!(
            binary.operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        ) {
            return None;
        }
        let (name, literal) = match (&binary.left, &binary.right) {
            (Expression::Identifier(identifier), Expression::Identifier(undefined))
                if undefined.name == "undefined" =>
            {
                (identifier.name.as_str(), smelt_hir::Absence::Undefined)
            }
            (Expression::Identifier(identifier), Expression::NullLiteral(_)) => {
                (identifier.name.as_str(), smelt_hir::Absence::Null)
            }
            _ => return None,
        };
        let strict = binary.operator == BinaryOperator::StrictInequality;
        let local = self.scope.lookup(name)?;
        let local_ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        match self.ctx.krate.types.get(local_ty).cloned() {
            Some(Type::Optional(..)) => self
                .narrow_out_absence(local_ty, strict.then_some(literal))
                .map(|narrowed| (name.to_owned(), narrowed)),
            Some(Type::Union(items)) => self
                .union_without_absent_arms(&items, strict.then_some(literal))
                .map(|narrowed| (name.to_owned(), narrowed)),
            _ => None,
        }
    }

    /// Return whether two branch types can be represented by one callable shape.
    pub(in crate::lowering) fn compatible_function_branch_types(
        &self,
        left: smelt_hir::TypeId,
        right: smelt_hir::TypeId,
    ) -> bool {
        let left = self.type_param_constraint_or_self(left);
        let right = self.type_param_constraint_or_self(right);
        let (Some(Type::Function(left_fn)), Some(Type::Function(right_fn))) = (
            self.ctx.krate.types.get(left),
            self.ctx.krate.types.get(right),
        ) else {
            return false;
        };
        left_fn.params.len() == right_fn.params.len() && left_fn.is_async == right_fn.is_async
    }

    /// Return the callable branch when the other branch is imprecise metadata.
    pub(in crate::lowering) fn single_function_branch_type(
        &self,
        left: smelt_hir::TypeId,
        right: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        let left = self.type_param_constraint_or_self(left);
        let right = self.type_param_constraint_or_self(right);
        match (
            self.ctx.krate.types.get(left),
            self.ctx.krate.types.get(right),
        ) {
            (Some(Type::Function(_)), Some(Type::Class { .. })) => Some(left),
            (Some(Type::Class { .. }), Some(Type::Function(_))) => Some(right),
            _ => None,
        }
    }

    /// The one of two callables that takes the other's arguments and more, where
    /// they agree on those and on what they give: `(i: number) => T` for
    /// `c ? (i: number) => T : () => T`. A function that reads fewer arguments
    /// can stand where more are given, so TypeScript joins the two to it.
    pub(in crate::lowering) fn callable_taking_more(
        &self,
        left: smelt_hir::TypeId,
        right: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        let types = &self.ctx.krate.types;
        let (Some(Type::Function(left_fn)), Some(Type::Function(right_fn))) =
            (types.get(left), types.get(right))
        else {
            return None;
        };
        let (longer_ty, longer, shorter) = if left_fn.params.len() > right_fn.params.len() {
            (left, left_fn, right_fn)
        } else {
            (right, right_fn, left_fn)
        };
        let agree = longer.params.starts_with(&shorter.params)
            && longer.return_ty == shorter.return_ty
            && longer.is_async == shorter.is_async
            && longer.rest.is_none()
            && shorter.rest.is_none();
        agree.then_some(longer_ty)
    }

    /// Recognize `value === undefined/null` guards whose true branch exits.
    pub(in crate::lowering) fn optional_none_inverse_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if !matches!(
            binary.operator,
            BinaryOperator::StrictEquality | BinaryOperator::Equality
        ) {
            return None;
        }
        let (name, literal) = match (&binary.left, &binary.right) {
            (Expression::Identifier(identifier), Expression::Identifier(undefined))
                if undefined.name == "undefined" =>
            {
                (identifier.name.as_str(), smelt_hir::Absence::Undefined)
            }
            (Expression::Identifier(identifier), Expression::NullLiteral(_)) => {
                (identifier.name.as_str(), smelt_hir::Absence::Null)
            }
            _ => return None,
        };
        let strict = binary.operator == BinaryOperator::StrictEquality;
        let local = self.scope.lookup(name)?;
        let local_ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        match self.ctx.krate.types.get(local_ty).cloned() {
            Some(Type::Optional(..)) => self
                .narrow_out_absence(local_ty, strict.then_some(literal))
                .map(|narrowed| (name.to_owned(), narrowed)),
            Some(Type::Union(items)) => self
                .union_without_absent_arms(&items, strict.then_some(literal))
                .map(|narrowed| (name.to_owned(), narrowed)),
            _ => None,
        }
    }

    /// Return whether a source statement always exits the current flow path.
    pub(in crate::lowering) fn statement_must_exit(statement: &Statement<'_>) -> bool {
        match statement {
            Statement::ReturnStatement(_)
            | Statement::BreakStatement(_)
            | Statement::ContinueStatement(_)
            | Statement::ThrowStatement(_) => true,
            Statement::BlockStatement(block) => {
                block.body.last().is_some_and(Self::statement_must_exit)
            }
            Statement::IfStatement(if_stmt) => {
                if_stmt.alternate.as_ref().is_some_and(|alternate| {
                    Self::statement_must_exit(&if_stmt.consequent)
                        && Self::statement_must_exit(alternate)
                })
            }
            _ => false,
        }
    }

    /// Return whether a no-else guarded branch unconditionally reassigns `name`
    /// to a non-nullish value on its taken path.
    ///
    /// This recognizes the ubiquitous default-initialization idiom
    /// `if (x == null) { x = <value>; }`: on the *not-taken* path the nullish
    /// guard's inverse already proves `x` is non-null, and on the *taken* path
    /// this reassignment makes it non-null too, so `x` is non-null after the `if`.
    /// Only a top-level (unconditionally reached) `x = <expr>` statement counts —
    /// an assignment nested inside another branch is not guaranteed to run — and
    /// the assigned value must not be a `null`/`undefined` literal. The last such
    /// top-level assignment wins, matching JavaScript's flow order.
    pub(in crate::lowering) fn branch_reassigns_to_nonnull(
        consequent: &Statement<'_>,
        name: &str,
    ) -> bool {
        let statements = match consequent {
            Statement::BlockStatement(block) => block.body.as_slice(),
            other => std::slice::from_ref(other),
        };
        let mut reassigned_nonnull = false;
        for statement in statements {
            let Statement::ExpressionStatement(expr_stmt) = statement else {
                continue;
            };
            let Expression::AssignmentExpression(assign) =
                expr_stmt.expression.without_parentheses()
            else {
                continue;
            };
            if assign.operator != oxc::syntax::operator::AssignmentOperator::Assign {
                continue;
            }
            let oxc::ast::ast::AssignmentTarget::AssignmentTargetIdentifier(target) = &assign.left
            else {
                // A destructuring assignment stores a part that may be absent.
                if crate::lowering::stmt::statements::assigned_names(&assign.left)
                    .iter()
                    .any(|written| written == name)
                {
                    reassigned_nonnull = false;
                }
                continue;
            };
            if target.name != name {
                continue;
            }
            reassigned_nonnull = !Self::expression_is_nullish_literal(&assign.right);
        }
        reassigned_nonnull
    }

    /// Collect the identifier names assigned at the top level of a branch.
    ///
    /// Only unconditionally reached assignments to an identifier (plain or compound)
    /// are gathered (assignments nested inside a further branch are excluded), so callers
    /// can reason about facts that hold on every path through the branch. Used
    /// with [`branch_reassigns_to_nonnull`] to compute branch-join narrowing.
    pub(in crate::lowering) fn branch_top_level_assigned_names(
        statement: &Statement<'_>,
    ) -> Vec<String> {
        let statements = match statement {
            Statement::BlockStatement(block) => block.body.as_slice(),
            other => std::slice::from_ref(other),
        };
        let mut names = Vec::new();
        for branch_statement in statements {
            let Statement::ExpressionStatement(expr_stmt) = branch_statement else {
                continue;
            };
            let Expression::AssignmentExpression(assign) =
                expr_stmt.expression.without_parentheses()
            else {
                continue;
            };
            for name in crate::lowering::stmt::statements::assigned_names(&assign.left) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }

    /// Return the non-null type of an optional local currently in scope.
    ///
    /// Reads the local's active (possibly already-narrowed) type and, when it
    /// is `Optional<T>` or a nullable union, returns the type with the
    /// `None`/`undefined` member removed. Returns `None` for locals that are
    /// unknown here or not nullable. Used to narrow a local after both arms of
    /// an if/else reassign it to a non-null value (branch-join narrowing).
    pub(in crate::lowering) fn optional_local_nonnull_type(
        &mut self,
        name: &str,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let local = self.scope.lookup(name)?;
        let local_ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        match self.ctx.krate.types.get(local_ty).cloned() {
            Some(Type::Optional(..)) => {
                Some(smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, local_ty).0)
            }
            Some(Type::Union(items)) => self.union_without_absent_arms(&items, None),
            _ => None,
        }
    }

    /// Return whether an expression is a `null` or `undefined` literal.
    fn expression_is_nullish_literal(expression: &Expression<'_>) -> bool {
        match expression {
            Expression::NullLiteral(_) => true,
            Expression::Identifier(identifier) => identifier.name == "undefined",
            Expression::ParenthesizedExpression(paren) => {
                Self::expression_is_nullish_literal(&paren.expression)
            }
            _ => false,
        }
    }

    /// Recognize `value === null` guard expressions.
    pub(in crate::lowering) fn null_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if !matches!(
            binary.operator,
            BinaryOperator::StrictEquality | BinaryOperator::Equality
        ) {
            return None;
        }
        let (Expression::Identifier(identifier), Expression::NullLiteral(_)) =
            (&binary.left, &binary.right)
        else {
            return None;
        };
        let name = identifier.name.to_string();
        // `x === null` holds only `null`.
        if binary.operator == BinaryOperator::StrictEquality {
            return Some((name, self.ctx.krate.types.intern(Type::NULL)));
        }
        // `x == null` holds whichever absent values `x` admits: `null`,
        // `undefined`, or either (`Option<JsNull>`), so a `null` read there
        // still prints and compares as `null`.
        let (undefined, null) = self.scope.lookup(&name).map_or((false, false), |local| {
            let local_ty = self
                .narrowed_type(&name)
                .unwrap_or_else(|| Self::local_ty(body, local));
            self.admitted_absences(local_ty)
        });
        let absent = if null {
            let base = self.ctx.krate.types.intern(Type::NULL);
            smelt_hir::type_normalize::rebuild_optional(
                &mut self.ctx.krate.types,
                base,
                undefined,
                false,
            )
        } else {
            // Only `undefined`, or a type stating neither: the `undefined`
            // reading a loose test always had.
            self.ctx.krate.types.intern(Type::UNDEFINED)
        };
        Some((name, absent))
    }

    /// Which absent values (`undefined`, `null`) a type admits: its optional
    /// layers, plus what the peeled base admits as a union's bare absent arms
    /// or as a bare absent type itself (`null | undefined` is the optional
    /// `null`).
    fn admitted_absences(&self, ty: smelt_hir::TypeId) -> (bool, bool) {
        let types = &self.ctx.krate.types;
        let (base, undefined, null) = smelt_hir::type_normalize::peel_optional(types, ty);
        let arms = match types.get(base) {
            Some(Type::Union(items)) => items.as_slice(),
            _ => std::slice::from_ref(&base),
        };
        arms.iter()
            .fold((undefined, null), |(u, n), arm| match types.get(*arm) {
                Some(Type::None(smelt_hir::Absence::Undefined)) => (true, n),
                Some(Type::None(smelt_hir::Absence::Null)) => (u, true),
                _ => (u, n),
            })
    }

    /// Recognize a bare local that tests FALSY while its present payload is
    /// always truthy: there it is nullish, so it narrows to `None`.
    ///
    /// `x: T | null` with `T` an object, function, list or other always-truthy
    /// surface has exactly one falsy inhabitant kind, the nullish one, so the
    /// branch where `x` is falsy (`if (!x) return x;`) sees `null`, as
    /// TypeScript's own narrowing does. Without it the branch read `x` at
    /// `T | null`: returning it from a function declared to answer `U | null`
    /// needed `Option<T>` -> `Option<U>`, which a generic `T`/`U` cannot
    /// convert, so the function's generics erased. A payload that can itself
    /// be falsy (`string`, `number`, `boolean`, a type parameter, a union) is
    /// left alone: there the falsy branch still holds `""`, `0` or `false`.
    fn falsy_optional_object_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::Identifier(identifier) = expression.without_parentheses() else {
            return None;
        };
        let name = identifier.name.as_str();
        let local = self.scope.lookup(name)?;
        let local_ty = match self.narrowed_type(name) {
            Some(ty) => ty,
            None => Self::local_ty_checked(body, local)?,
        };
        let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(local_ty).cloned() else {
            return None;
        };
        if !self.type_is_always_truthy_object_surface(inner) {
            return None;
        }
        // The falsy branch holds the optional's own absent values: `null`,
        // `undefined`, or either (`null | undefined`'s optional `null`).
        let (_, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, local_ty);
        let base = self
            .ctx
            .krate
            .types
            .intern(if null { Type::NULL } else { Type::UNDEFINED });
        let absent = smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            base,
            undefined && null,
            false,
        );
        Some((name.to_owned(), absent))
    }

    /// Recognize bare truthiness guards that remove `undefined`/`None` from locals.
    pub(in crate::lowering) fn truthy_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let name = match expression {
            Expression::Identifier(identifier) => identifier.name.as_str(),
            // A TRUTHY optional chain rooted at a local (`x?.a`, `x?.a.b`,
            // `x?.m()`) proves the root present: a nullish root makes the
            // whole chain `undefined`, which is falsy. So `if (!x?.length)
            // return` leaves `x` narrowed to its present type afterwards.
            Expression::ChainExpression(chain) => Self::optional_chain_root_name(chain)?,
            _ => return None,
        };
        let local = self.scope.lookup(name)?;
        let local_ty = match self.narrowed_type(name) {
            Some(ty) => ty,
            None => Self::local_ty_checked(body, local)?,
        };
        match self.ctx.krate.types.get(local_ty).cloned() {
            // A truthy value is neither `null` nor `undefined`: every optional
            // layer goes.
            Some(Type::Optional(..)) => Some((
                name.to_owned(),
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, local_ty).0,
            )),
            // A truthy value is neither `null` nor `undefined`: both bare
            // absent arms go.
            Some(Type::Union(items)) => self
                .union_without_absent_arms(&items, None)
                .map(|narrowed| (name.to_owned(), narrowed)),
            _ => None,
        }
    }

    /// Name of the local an optional chain is rooted at, when the root is a
    /// plain identifier reached through member reads and calls.
    fn optional_chain_root_name<'b>(
        chain: &'b oxc::ast::ast::ChainExpression<'_>,
    ) -> Option<&'b str> {
        use oxc::ast::ast::ChainElement;
        let mut current: &Expression<'_> = match &chain.expression {
            ChainElement::StaticMemberExpression(member) => &member.object,
            ChainElement::ComputedMemberExpression(member) => &member.object,
            ChainElement::CallExpression(call) => &call.callee,
            _ => return None,
        };
        loop {
            current = match current {
                Expression::Identifier(identifier) => return Some(identifier.name.as_str()),
                Expression::StaticMemberExpression(member) => &member.object,
                Expression::ComputedMemberExpression(member) => &member.object,
                Expression::CallExpression(call) => &call.callee,
                Expression::ParenthesizedExpression(inner) => &inner.expression,
                _ => return None,
            };
        }
    }
}
