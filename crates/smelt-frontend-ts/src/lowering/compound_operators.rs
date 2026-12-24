//! The value of a compound write or an update: `o.v += 1`, `o.v **= 2`, `o.v++`.
//!
//! ```ts
//! function add(o: { v: number | string }, k: { v: number | string }): void {
//!   if (typeof o.v === "number") { k.v = "4"; o.v += 1; }
//! }
//! ```
//!
//! TypeScript types the read of `o.v` by the test around it. When `o` and `k` are
//! one object the place holds a string by then, and JavaScript's `+` joins text:
//! `41`. The place is stored as its declared union, so the operator runs on the arm
//! it holds, each arm by its own rule, and the result goes back into the union.
//!
//! ```ignore
//! held = o.v;
//! o.v = if held is number { held + 1 } else { held + "1" };
//! ```
//!
//! An object becomes a primitive first: by its `valueOf` when it has one, else as
//! its text. An arm with no rule here (a symbol, a bigint beside a number), or whose
//! result the union has no arm for, throws a `TypeError`.

use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::to_primitive::{OwnConversion, PrimitiveHint};
use crate::lowering::union_member_read::ArmGuard;
use oxc::span::Span as SourceSpan;
use smelt_hir::{
    BinOp, Body, Expr, ExprId, ExprKind, Literal, LocalDecl, Pattern, PrimitiveCastOp, Stmt, Type,
    TypeId, UnknownKind, type_normalize::peel_optional,
};

/// What a compound write or an update does with the value it reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::lowering) enum PlaceOperator {
    /// `place op= right`.
    Binary(BinOp),
    /// `place **= right`.
    Power,
}

/// An operator over the arms of a union.
#[expect(
    variant_size_differences,
    reason = "a small `Copy` value, passed on and never stored"
)]
#[derive(Clone, Copy)]
enum ArmOperation {
    /// `held op right`.
    Compound(PlaceOperator, ExprId),
    /// `++` or `--`: `held` as a number, one step on.
    Step(BinOp),
    /// The value `held++` answers: `held` as a number.
    Numeric,
}

/// The place an operator reads, and the types it can store there.
struct UnionPlace {
    /// The declared type of the place.
    declared: TypeId,
    /// The type the tests around the operator leave; `None` where the place is
    /// read as declared, as under a type assertion (`(o.v as number) += 1`).
    narrowed: Option<TypeId>,
    /// The arms of the declared union.
    arms: Vec<TypeId>,
    /// Where the operator is spelled.
    span: SourceSpan,
}

impl ModuleBuilder<'_> {
    /// The value `current op= right` stores, `current` being the place as a read
    /// there has it.
    pub(in crate::lowering) fn compound_value(
        &mut self,
        op: PlaceOperator,
        current: ExprId,
        right: ExprId,
        span: SourceSpan,
        body: &mut Body,
    ) -> ExprId {
        if let Some(value) =
            self.value_by_arm(current, ArmOperation::Compound(op, right), span, body)
        {
            return value;
        }
        // A place of numbers alone stores a number, whatever is added to it.
        let place_ty = Self::expr_ty(body, current);
        let is_narrowed = matches!(
            body.expr_at(current).map(|read| &read.kind),
            Some(ExprKind::TypeAssert { .. })
        );
        let holds_numbers = matches!(
            self.ctx.krate.types.get(place_ty),
            Some(Type::Float | Type::BigInt)
        );
        let stored = (holds_numbers && !is_narrowed).then_some(place_ty);
        self.operator_value(op, (current, right), stored, span, body)
    }

    /// The value `current++` or `current--` stores, one `op` step on.
    pub(in crate::lowering) fn stepped_value(
        &mut self,
        op: BinOp,
        current: ExprId,
        span: SourceSpan,
        body: &mut Body,
    ) -> ExprId {
        self.value_by_arm(current, ArmOperation::Step(op), span, body)
            .unwrap_or_else(|| self.step(op, current, span, body))
    }

    /// The number (or bigint) `current++` answers: the place before its write.
    pub(in crate::lowering) fn counted_value(
        &mut self,
        current: ExprId,
        span: SourceSpan,
        body: &mut Body,
    ) -> ExprId {
        self.value_by_arm(current, ArmOperation::Numeric, span, body)
            .unwrap_or_else(|| self.number_operand_of_read(current, body))
    }

    /// `left op right` for operands of settled types, of the type `stored` when
    /// the place it goes into settles that.
    fn operator_value(
        &mut self,
        op: PlaceOperator,
        (left, right): (ExprId, ExprId),
        stored: Option<TypeId>,
        span: SourceSpan,
        body: &mut Body,
    ) -> ExprId {
        let at = self.span(span.start, span.end);
        let op = match op {
            PlaceOperator::Binary(op) => op,
            PlaceOperator::Power => {
                if let Some(power) = self.bigint_power(left, right, at, body) {
                    return power;
                }
                let base = self.number_operand_of_read(left, body);
                let exponent = self.number_operand_of_read(right, body);
                let number = self.ctx.krate.types.intern(Type::Float);
                return body.push_expr(Expr {
                    kind: ExprKind::NumericPow { base, exponent },
                    ty: number,
                    span: at,
                });
            }
        };
        let (lhs, rhs) = if self.binary_operands_are_numeric(op, left, right, body) {
            (
                self.number_operand_of_read(left, body),
                self.number_operand_of_read(right, body),
            )
        } else if op == BinOp::Add {
            let right_at = self.operand_span(right, body);
            let right_span = SourceSpan::new(right_at.start, right_at.end);
            self.compound_addition_operands(left, right, right_span, body)
        } else {
            self.numeric_primitive_operands(op, left, right, body)
        };
        let (lhs_ty, rhs_ty) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        // The checker types the whole expression; one arm of it may still add two
        // numbers where the others join text.
        let ty = match stored {
            Some(place_ty) => place_ty,
            None if self.is_countable(lhs_ty) && self.is_countable(rhs_ty) => {
                self.binary_result_type(op, lhs_ty, rhs_ty)
            }
            None => self.operator_value_type(op, lhs_ty, rhs_ty, span),
        };
        self.bigint_fallible_binary(op, lhs, rhs, at, body)
            .unwrap_or_else(|| {
                body.push_expr(Expr {
                    kind: ExprKind::BinOp { op, lhs, rhs },
                    ty,
                    span: at,
                })
            })
    }

    /// `value` as a number, one `op` step on.
    fn step(&mut self, op: BinOp, value: ExprId, span: SourceSpan, body: &mut Body) -> ExprId {
        let lhs = self.number_operand_of_read(value, body);
        let ty = Self::expr_ty(body, lhs);
        let at = self.span(span.start, span.end);
        let rhs = body.push_expr(Expr {
            kind: ExprKind::Literal(self.unit_step_literal(ty)),
            ty,
            span: at,
        });
        body.push_expr(Expr {
            kind: ExprKind::BinOp { op, lhs, rhs },
            ty,
            span: at,
        })
    }

    /// `operation` on `current`, a place declared as a union, by the arm it
    /// holds. `None` for any other operand, and where no arm the tests excluded
    /// has a rule: the narrowed read throws for those by itself.
    fn value_by_arm(
        &mut self,
        current: ExprId,
        operation: ArmOperation,
        span: SourceSpan,
        body: &mut Body,
    ) -> Option<ExprId> {
        let (place, narrowed) = if let ExprKind::TypeAssert { value } = &body.expr_at(current)?.kind
        {
            // A local's narrowing holds: no other name reaches it.
            if matches!(body.expr_at(*value)?.kind, ExprKind::Local(_)) {
                return None;
            }
            (*value, Some(Self::expr_ty(body, current)))
        } else {
            (current, None)
        };
        let declared = Self::expr_ty(body, place);
        let (present, undefined, null) = peel_optional(&self.ctx.krate.types, declared);
        let Some(Type::Union(arms)) = self.ctx.krate.types.get(present).cloned() else {
            return None;
        };
        let read = UnionPlace {
            declared,
            narrowed,
            arms,
            span,
        };
        // Text beside a union of primitives takes any arm as it is, which
        // `smelt-mir` sees by itself (`passes::wide_reads`).
        if let ArmOperation::Compound(PlaceOperator::Binary(BinOp::Add), right) = operation
            && self.is_text_operand(right, body)
            && !undefined
            && !null
            && read.arms.iter().all(|arm| self.is_primitive(*arm))
        {
            return None;
        }
        let mut statements = Vec::new();
        let held = self.held_once(place, span, &mut statements, body);
        let bound = match operation {
            ArmOperation::Compound(op, right) => {
                ArmOperation::Compound(op, self.held_once(right, span, &mut statements, body))
            }
            ArmOperation::Step(_) | ArmOperation::Numeric => operation,
        };
        let value = self.arm_values(&read, held, bound, (undefined, null), body)?;
        let at = self.span(span.start, span.end);
        Some(self.evaluated_in_place(body, at, statements, value))
    }

    /// `operation`'s value for each absent value the place may hold.
    fn absent_arm_values(
        &mut self,
        place: &UnionPlace,
        operation: ArmOperation,
        absences: (bool, bool),
        body: &mut Body,
    ) -> Vec<(ArmGuard, ExprId)> {
        let at = self.span(place.span.start, place.span.end);
        let mut values = Vec::new();
        for (admitted, kind, absent, absent_ty) in [
            (
                absences.0,
                UnknownKind::Undefined,
                Literal::Undefined,
                Type::UNDEFINED,
            ),
            (absences.1, UnknownKind::Null, Literal::None, Type::NULL),
        ] {
            if admitted {
                let ty = self.ctx.krate.types.intern(absent_ty);
                let word = body.push_expr(Expr {
                    kind: ExprKind::Literal(absent),
                    ty,
                    span: at,
                });
                if let Some(value) = self.arm_value(place, word, operation, body) {
                    values.push((ArmGuard::Kind(kind), value));
                }
            }
        }
        values
    }

    /// The chain of `operation`'s value for each arm of `place` that has a rule.
    fn arm_values(
        &mut self,
        place: &UnionPlace,
        held: ExprId,
        operation: ArmOperation,
        absences: (bool, bool),
        body: &mut Body,
    ) -> Option<ExprId> {
        let at = self.span(place.span.start, place.span.end);
        let mut values = self.absent_arm_values(place, operation, absences, body);
        let complete = values.len() == usize::from(absences.0) + usize::from(absences.1);
        let mut beyond_test = !values.is_empty();
        let kept = place.narrowed.map_or_else(Vec::new, |ty| self.arms_of(ty));
        let mut ruled = None;
        let mut refused_guards = Vec::new();
        let mut untested = Vec::new();
        for arm in &place.arms {
            let projected = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: held },
                ty: *arm,
                span: at,
            });
            let value = self.arm_value(place, projected, operation, body);
            beyond_test |= value.is_some() && !kept.contains(arm);
            ruled = ruled.or_else(|| value.map(|_| *arm));
            match (self.union_arm_guard(*arm), value) {
                (ArmGuard::None, answer) => untested.push(answer),
                // Two arms with one test (a list and a tuple) have none.
                (guard, answer) if self.is_shared_guard(&guard, &place.arms) => {
                    untested.push(answer);
                }
                (guard, Some(answer)) => values.push((guard, answer)),
                (guard, None) => refused_guards.push(guard),
            }
        }
        if !beyond_test {
            return None;
        }
        let expected = place.narrowed.or(ruled)?;
        // One arm without a test (a record) is what the tests of all others leave.
        let remaining = if complete && let [Some(answer)] = *untested.as_slice() {
            Some(answer)
        } else {
            self.untested_text(place, held, &untested, operation, body)
        };
        if let Some(answer) = remaining {
            for guard in refused_guards {
                let refused = self.refused_arm(place, held, expected, operation, body);
                values.push((guard, refused));
            }
            values.push((ArmGuard::None, answer));
        } else if !(complete && untested.is_empty() && refused_guards.is_empty()) {
            // A refused class is an instance of its base too, which may have a rule.
            for guard in refused_guards {
                if values
                    .iter()
                    .any(|(other, _)| self.guard_covers(other, &guard))
                {
                    let refused = self.refused_arm(place, held, expected, operation, body);
                    values.push((guard, refused));
                }
            }
            let refused = self.refused_arm(place, held, expected, operation, body);
            values.push((ArmGuard::None, refused));
        }
        let result = self.joined_type(place, &values, body)?;
        self.union_arm_chain(held, values, result, at, body)
    }

    /// Whether `guard` holds for more than one of `arms`: a list and a tuple are
    /// both arrays, and `typeof` says `function` for every function type.
    fn is_shared_guard(&self, guard: &ArmGuard, arms: &[TypeId]) -> bool {
        let same = arms.iter().filter(|arm| {
            matches!(
                (guard, self.union_arm_guard(**arm)),
                (
                    ArmGuard::Kind(UnknownKind::Array),
                    ArmGuard::Kind(UnknownKind::Array)
                ) | (
                    ArmGuard::Kind(UnknownKind::Function),
                    ArmGuard::Kind(UnknownKind::Function)
                )
            )
        });
        same.count() > 1
    }

    /// `+` on the arms no test tells apart, when it joins text for each of them:
    /// the text of the union, whichever arm it holds. `None` when one of
    /// `answers`, the values of those arms, is missing or no text.
    fn untested_text(
        &mut self,
        place: &UnionPlace,
        held: ExprId,
        answers: &[Option<ExprId>],
        operation: ArmOperation,
        body: &mut Body,
    ) -> Option<ExprId> {
        let ArmOperation::Compound(op, right) = operation else {
            return None;
        };
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let joins_text = answers.len() > 1
            && answers
                .iter()
                .all(|answer| answer.is_some_and(|value| Self::expr_ty(body, value) == string_ty));
        if !joins_text {
            return None;
        }
        let joined = self.text_arm(right, place.span, body)?;
        let union_text = body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToString,
                operand: held,
            },
            ty: string_ty,
            span: self.span(place.span.start, place.span.end),
        });
        Some(self.operator_value(op, (union_text, joined), None, place.span, body))
    }

    /// `operation` on an arm that has no rule: it throws, as a read at the type
    /// `expected` does.
    fn refused_arm(
        &mut self,
        place: &UnionPlace,
        held: ExprId,
        expected: TypeId,
        operation: ArmOperation,
        body: &mut Body,
    ) -> ExprId {
        let asserted = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: held },
            ty: expected,
            span: self.span(place.span.start, place.span.end),
        });
        match operation {
            ArmOperation::Compound(op, right) => {
                self.operator_value(op, (asserted, right), None, place.span, body)
            }
            ArmOperation::Step(op) => self.step(op, asserted, place.span, body),
            ArmOperation::Numeric => self.number_operand_of_read(asserted, body),
        }
    }

    /// `operation` on `value`, the held arm; `None` without a rule for it, or
    /// without an arm of the place for the result.
    fn arm_value(
        &mut self,
        place: &UnionPlace,
        value: ExprId,
        operation: ArmOperation,
        body: &mut Body,
    ) -> Option<ExprId> {
        let result = match operation {
            ArmOperation::Compound(op, right) => {
                self.arm_operation(place, op, value, right, body)?
            }
            ArmOperation::Step(op) => {
                let number = self.numeric_arm(value, place.span, body)?;
                self.step(op, number, place.span, body)
            }
            // The write that follows stores a number of this type, one step on.
            ArmOperation::Numeric => self.numeric_arm(value, place.span, body)?,
        };
        self.place_takes(place, Self::expr_ty(body, result))
            .then_some(result)
    }

    /// Whether `place` stores a value of type `ty`: one of its arms, or any.
    fn place_takes(&self, place: &UnionPlace, ty: TypeId) -> bool {
        place.arms.contains(&ty) || peel_optional(&self.ctx.krate.types, place.declared).0 == ty
    }

    /// `left op right` as JavaScript computes it for operands of these two
    /// types: `+` joins text when either side is text or an object, and every
    /// other operator converts both sides to numbers.
    fn arm_operation(
        &mut self,
        place: &UnionPlace,
        op: PlaceOperator,
        left: ExprId,
        right: ExprId,
        body: &mut Body,
    ) -> Option<ExprId> {
        let span = place.span;
        let hint = if op == PlaceOperator::Binary(BinOp::Add) {
            PrimitiveHint::Default
        } else {
            PrimitiveHint::Number
        };
        let left = self.arm_primitive(left, hint, span, body)?;
        let right = self.arm_primitive(right, hint, span, body)?;
        let joins = op == PlaceOperator::Binary(BinOp::Add) && self.is_text_operand(left, body);
        let choices = self.arms_of(Self::expr_ty(body, right));
        let split = !joins || !choices.iter().all(|arm| self.is_primitive(*arm));
        if choices.len() > 1 && split {
            return self.by_right_arm(place, op, left, right, body);
        }
        if op == PlaceOperator::Binary(BinOp::Add)
            && [left, right]
                .into_iter()
                .any(|side| !self.is_countable(Self::expr_ty(body, side)))
        {
            let union_text = self.text_arm(left, span, body)?;
            let joined = self.text_arm(right, span, body)?;
            return Some(self.operator_value(op, (union_text, joined), None, span, body));
        }
        let lhs = self.numeric_arm(left, span, body)?;
        let rhs = self.numeric_arm(right, span, body)?;
        let bigints = [lhs, rhs].map(|side| self.is_bigint_type(Self::expr_ty(body, side)));
        // A bigint beside a number, and `>>>` on bigints, are a `TypeError`.
        let throws =
            bigints[0] != bigints[1] || (bigints[0] && op == PlaceOperator::Binary(BinOp::UShr));
        (!throws).then(|| self.operator_value(op, (lhs, rhs), None, span, body))
    }

    /// [`Self::arm_operation`] for a `right` that is a union itself: by the arm
    /// it holds. `None` when one of its arms has no rule.
    fn by_right_arm(
        &mut self,
        place: &UnionPlace,
        op: PlaceOperator,
        left: ExprId,
        right: ExprId,
        body: &mut Body,
    ) -> Option<ExprId> {
        let right_ty = Self::expr_ty(body, right);
        let (_, undefined, null) = peel_optional(&self.ctx.krate.types, right_ty);
        if undefined || null {
            return None;
        }
        let at = self.span(place.span.start, place.span.end);
        // Each arm's value reads `left`, and only one of them runs.
        let mut statements = Vec::new();
        let left = self.held_once(left, place.span, &mut statements, body);
        let mut values = Vec::new();
        for arm in self.arms_of(right_ty) {
            let projected = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: right },
                ty: arm,
                span: at,
            });
            let value = self.arm_operation(place, op, left, projected, body)?;
            if !self.place_takes(place, Self::expr_ty(body, value)) {
                return None;
            }
            values.push((self.union_arm_guard(arm), value));
        }
        // An arm without a test is what the tests of the others leave.
        values.sort_by_key(|(guard, _)| matches!(guard, ArmGuard::None));
        let result = self.joined_type(place, &values, body)?;
        let value = self.union_arm_chain(right, values, result, at, body)?;
        Some(self.evaluated_in_place(body, at, statements, value))
    }

    /// The type of a chain of `values`: their one type, else that of `place`.
    fn joined_type(
        &self,
        place: &UnionPlace,
        values: &[(ArmGuard, ExprId)],
        body: &Body,
    ) -> Option<TypeId> {
        let mut types = values.iter().map(|(_, value)| Self::expr_ty(body, *value));
        let first = types.next()?;
        Some(if types.all(|ty| ty == first) {
            first
        } else {
            peel_optional(&self.ctx.krate.types, place.declared).0
        })
    }

    /// `value` as JavaScript's `ToNumeric` gives it: a bigint stays one, and
    /// everything else is a number. `None` for a type without a rule here.
    fn numeric_arm(&mut self, value: ExprId, span: SourceSpan, body: &mut Body) -> Option<ExprId> {
        let value = self.arm_primitive(value, PrimitiveHint::Number, span, body)?;
        let ty = Self::expr_ty(body, value);
        let number = self.ctx.krate.types.intern(Type::Float);
        let at = self.span(span.start, span.end);
        let kind = match self.ctx.krate.types.get(ty) {
            Some(Type::Float | Type::BigInt) => return Some(value),
            Some(Type::None(smelt_hir::Absence::Undefined)) => {
                ExprKind::Literal(Literal::Float(f64::NAN))
            }
            Some(Type::None(smelt_hir::Absence::Null)) => ExprKind::Literal(Literal::Float(0.0)),
            Some(Type::Bool | Type::String) => ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand: value,
            },
            Some(Type::Class { .. }) if self.type_is_known_date_value(ty) => {
                ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToJsNumber,
                    operand: value,
                }
            }
            _ => {
                let text = self.text_arm(value, span, body)?;
                ExprKind::PrimitiveCast {
                    op: PrimitiveCastOp::ToJsNumber,
                    operand: text,
                }
            }
        };
        Some(body.push_expr(Expr {
            kind,
            ty: number,
            span: at,
        }))
    }

    /// `value` as an operator takes it under `hint`: the primitive an object
    /// converts itself to (`lowering::to_primitive`), else itself. `None` when
    /// only the object can say at run time what it converts to, or when that is
    /// no primitive.
    fn arm_primitive(
        &mut self,
        value: ExprId,
        hint: PrimitiveHint,
        span: SourceSpan,
        body: &mut Body,
    ) -> Option<ExprId> {
        let ty = Self::expr_ty(body, value);
        let Some(conversion) = self.own_conversion(ty, hint) else {
            return Some(value);
        };
        if matches!(conversion, OwnConversion::Dynamic) {
            return None;
        }
        let at = self.span(span.start, span.end);
        let answer = self.call_own_conversion(value, conversion, hint, at, body);
        self.is_primitive(Self::expr_ty(body, answer))
            .then_some(answer)
    }

    /// `value` as the text JavaScript's `+` joins; `None` for a type without a
    /// rule here.
    fn text_arm(&mut self, value: ExprId, span: SourceSpan, body: &mut Body) -> Option<ExprId> {
        let ty = Self::expr_ty(body, value);
        let held = self.ctx.krate.types.get(ty)?;
        let converts = if let Type::Union(arms) = held {
            // A union of primitives converts arm by arm where it is written.
            arms.iter().all(|arm| self.is_primitive(*arm))
        } else {
            !matches!(
                held,
                Type::Symbol | Type::Unknown | Type::Never | Type::TypeParam { .. }
            )
        };
        if !converts {
            return None;
        }
        let converted = self.string_conversion_operand(value, span.start, span.end, body);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        if Self::expr_ty(body, converted) == string_ty {
            return Some(converted);
        }
        Some(body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToString,
                operand: converted,
            },
            ty: string_ty,
            span: self.span(span.start, span.end),
        }))
    }

    /// `value` read once: itself when it is a literal or a local, else a new
    /// local that `statements` bind.
    fn held_once(
        &mut self,
        value: ExprId,
        span: SourceSpan,
        statements: &mut Vec<Stmt>,
        body: &mut Body,
    ) -> ExprId {
        if matches!(
            body.expr_at(value).map(|expr| &expr.kind),
            Some(ExprKind::Literal(_) | ExprKind::Local(_))
        ) {
            return value;
        }
        let ty = Self::expr_ty(body, value);
        let at = self.span(span.start, span.end);
        let name = self.intern_synthesized_name("__smelt_held");
        let local = body.push_local(LocalDecl {
            name: Some(name),
            ty,
            mutable: false,
            span: at,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        statements.push(Stmt::Let {
            pat,
            ty,
            value: Some(value),
        });
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span: at,
        })
    }

    /// The arms of `ty`: its own when it is a union, else itself.
    pub(in crate::lowering) fn arms_of(&self, ty: TypeId) -> Vec<TypeId> {
        let (present, ..) = peel_optional(&self.ctx.krate.types, ty);
        match self.ctx.krate.types.get(present) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![present],
        }
    }

    /// Whether `value` is text.
    fn is_text_operand(&self, value: ExprId, body: &Body) -> bool {
        self.ctx.krate.types.get(Self::expr_ty(body, value)) == Some(&Type::String)
    }

    /// Whether `ty` is a primitive with a text and a number of its own.
    fn is_primitive(&self, ty: TypeId) -> bool {
        self.is_countable(ty) || self.ctx.krate.types.get(ty) == Some(&Type::String)
    }

    /// Whether `+` adds a value of `ty`, where the other side is not text.
    fn is_countable(&self, ty: TypeId) -> bool {
        matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::Float | Type::BigInt | Type::Bool | Type::None(_))
        )
    }
}
