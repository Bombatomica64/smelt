//! Operator expressions: binary, unary, `in`, `delete` and `void`.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_text;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::resolve::ValueBinding;
use crate::lowering::{
    BinOp, BinaryOperator, Body, ChainElement, Expr, ExprKind, Expression, Item, Literal,
    ModuleBuilder, PrimitiveCastOp, SmeltError, Span, Stmt, Type, UnaryOp, UnaryOperator,
};
use crate::module_graph::runs_code;
use oxc::span::GetSpan;
use smelt_hir::{ErasureReason, PropertyLookup};

impl ModuleBuilder<'_> {
    /// Lower a binary expression.
    pub(in crate::lowering) fn binary_expression(
        &mut self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // `instanceof` and `in` are not arithmetic/comparison operators that map
        // onto a `BinOp`; they have dedicated lowering (predicate and key-membership
        // respectively).
        if binary.operator == BinaryOperator::Instanceof {
            return self.instanceof_expression(binary, body);
        }
        if binary.operator == BinaryOperator::In {
            return self.in_expression(binary, body);
        }
        if binary.operator == BinaryOperator::Exponential {
            let base = self.expression(&binary.left, body)?;
            let exponent = self.expression(&binary.right, body)?;
            let span = self.span(binary.span.start, binary.span.end);
            return Ok(self.power(base, exponent, span, body));
        }
        let op = match binary.operator {
            BinaryOperator::Addition => BinOp::Add,
            BinaryOperator::Subtraction => BinOp::Sub,
            BinaryOperator::Multiplication => BinOp::Mul,
            BinaryOperator::Division => BinOp::Div,
            BinaryOperator::Remainder => BinOp::Rem,
            // `===`/`!==` keep JS reference semantics (`JsStrictEq`); `==`/`!=`
            // stay structural (`Eq`).
            BinaryOperator::StrictEquality => BinOp::JsStrictEq,
            BinaryOperator::Equality => BinOp::Eq,
            BinaryOperator::StrictInequality => BinOp::JsStrictNotEq,
            BinaryOperator::Inequality => BinOp::NotEq,
            BinaryOperator::LessThan => BinOp::Lt,
            BinaryOperator::LessEqualThan => BinOp::Lte,
            BinaryOperator::GreaterThan => BinOp::Gt,
            BinaryOperator::GreaterEqualThan => BinOp::Gte,
            BinaryOperator::ShiftLeft => BinOp::Shl,
            BinaryOperator::ShiftRight => BinOp::Shr,
            BinaryOperator::ShiftRightZeroFill => BinOp::UShr,
            BinaryOperator::BitwiseAnd => BinOp::BitAnd,
            BinaryOperator::BitwiseOR => BinOp::BitOr,
            BinaryOperator::BitwiseXOR => BinOp::BitXor,
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(binary.span.start, binary.span.end),
                    format!("binary operator is not lowered yet: {:?}", binary.operator),
                ));
            }
        };
        let (mut lhs, mut rhs) = self.binary_operands(op, binary, body)?;
        if let Some(sum) = self.sum_of_cast_texts(op, (lhs, rhs), binary.span, body) {
            return Ok(sum);
        }
        let sides = (lhs, rhs);
        (lhs, rhs) = self.converted_operands(op, lhs, rhs, binary, body);

        let lhs_ty = Self::expr_ty(body, lhs);
        let rhs_ty = Self::expr_ty(body, rhs);
        let op = self.loose_equality_op(op, lhs_ty, rhs_ty);
        // Erased operands beside a place for a string are joined into one.
        let joins = op == BinOp::Add
            && type_hint.is_some_and(|hint| self.ctx.krate.types.get(hint) == Some(&Type::String))
            && [lhs_ty, rhs_ty]
                .into_iter()
                .any(|ty| self.is_string_compatible_type(ty) || self.type_contains_unknown(ty));
        let ty = if joins {
            self.ctx.krate.types.intern(Type::String)
        } else {
            self.operator_value_type(op, lhs_ty, rhs_ty, binary.span)
        };
        let span = self.span(binary.span.start, binary.span.end);
        if let Some(call) = self.bigint_fallible_binary(op, lhs, rhs, span, body) {
            return Ok(call);
        }
        let answer = body.push_expr(Expr {
            kind: ExprKind::BinOp { op, lhs, rhs },
            ty,
            span,
        });
        Self::note_equality(answer, binary.operator, (lhs, rhs), body);
        self.note_computation(answer, op, sides, body);
        Ok(answer)
    }

    /// Notes that `answer`, what the operator `op` makes of the numbers `lhs` and `rhs`,
    /// takes them for numbers by their types.
    pub(in crate::lowering) fn note_computation(
        &self,
        answer: smelt_hir::ExprId,
        op: BinOp,
        (lhs, rhs): (smelt_hir::ExprId, smelt_hir::ExprId),
        body: &mut Body,
    ) {
        if !op.is_equality() && self.is_number_read(lhs, body) && self.is_number_read(rhs, body) {
            let question = smelt_hir::ValueQuestion::Computes(op, rhs);
            body.note_typed_answer(answer, smelt_hir::TypedAnswer::new(lhs, question));
        }
    }

    /// Whether `value` is a number by its type, or absent.
    fn is_number_read(&self, value: smelt_hir::ExprId, body: &Body) -> bool {
        let types = &self.ctx.krate.types;
        let present = smelt_hir::type_normalize::peel_optional(types, Self::expr_ty(body, value)).0;
        types.get(present) == Some(&Type::Float)
    }

    /// Notes that `answer` takes the number `value` for one by its type, to ask
    /// `question` of it.
    pub(in crate::lowering) fn note_number(
        &self,
        answer: smelt_hir::ExprId,
        value: smelt_hir::ExprId,
        question: smelt_hir::ValueQuestion,
        body: &mut Body,
    ) {
        if self.is_number_read(value, body) {
            body.note_typed_answer(answer, smelt_hir::TypedAnswer::new(value, question));
        }
    }

    /// `(a as string) + (b as string)` of two erased values: what they hold decides
    /// between joining and adding, and the program says it is a string.
    fn sum_of_cast_texts(
        &mut self,
        op: BinOp,
        (lhs, rhs): (smelt_hir::ExprId, smelt_hir::ExprId),
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let string = self.ctx.krate.types.intern(Type::String);
        if op != BinOp::Add || [lhs, rhs].map(|side| Self::expr_ty(body, side)) != [string; 2] {
            return None;
        }
        let (lhs, rhs) = (body.written_cast(lhs)?, body.written_cast(rhs)?);
        let span = self.span(span.start, span.end);
        let sum = body.push_expr(Expr {
            kind: ExprKind::BinOp { op, lhs, rhs },
            ty: self.unknown_type(NotNewErasure::ErasedUpstream),
            span,
        });
        Some(body.push_written_cast(sum, string, span))
    }

    /// Notes that `answer`, the comparison `operator` makes of `lhs` and `rhs`, may
    /// have been chosen by their types ([`Self::loose_equality_op`]).
    pub(in crate::lowering) fn note_equality(
        answer: smelt_hir::ExprId,
        operator: BinaryOperator,
        (lhs, rhs): (smelt_hir::ExprId, smelt_hir::ExprId),
        body: &mut Body,
    ) {
        let op = match operator {
            BinaryOperator::StrictEquality => BinOp::JsStrictEq,
            BinaryOperator::StrictInequality => BinOp::JsStrictNotEq,
            BinaryOperator::Equality => BinOp::JsLooseEq,
            BinaryOperator::Inequality => BinOp::JsLooseNotEq,
            _ => return,
        };
        let question = smelt_hir::ValueQuestion::Compares(op, rhs);
        body.note_typed_answer(answer, smelt_hir::TypedAnswer::new(lhs, question));
    }

    /// The type of `op` applied to operands of these types, spelled at `span`:
    /// a binary expression, or the compound assignment that stores its value.
    pub(in crate::lowering) fn operator_value_type(
        &mut self,
        op: BinOp,
        lhs_ty: smelt_hir::TypeId,
        rhs_ty: smelt_hir::TypeId,
        span: oxc::span::Span,
    ) -> smelt_hir::TypeId {
        // Erased operands say nothing about `+`; the checker may know it concatenates.
        if op == BinOp::Add && self.checker_types_as_string(span.start, span.end) {
            return self.ctx.krate.types.intern(Type::String);
        }
        self.dynamic_addition_type(op, lhs_ty, rhs_ty, span.start, span.end)
            .unwrap_or_else(|| self.binary_result_type(op, lhs_ty, rhs_ty))
    }

    /// The operands of `op` as JavaScript converts them: a `+` beside a
    /// string concatenates (`null_absent_concat_operands`), and an operator
    /// that applies `ToNumber` makes an absent `number` `NaN`. An unproven read
    /// of a module binding (`Self::module_global_read`) handled either way, as
    /// Node handles `undefined`, is no longer pending: `undefined + "s"` beside
    /// a present string, and `ToNumber(undefined)` of a `number`.
    pub(in crate::lowering) fn converted_operands(
        &mut self,
        op: BinOp,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) -> (smelt_hir::ExprId, smelt_hir::ExprId) {
        let (mut lhs, mut rhs) = (lhs, rhs);
        if op == BinOp::Add {
            // `"x" + m.get(k)!` writes the word of an absent value.
            let is_string = |this: &Self, operand, within: &Body| {
                this.ctx.krate.types.get(Self::expr_ty(within, operand)) == Some(&Type::String)
            };
            if is_string(self, lhs, body) {
                rhs = self.absence_kept(rhs, body);
            }
            if is_string(self, rhs, body) {
                lhs = self.absence_kept(lhs, body);
            }
            let present_string = |this: &Self, operand| {
                this.ctx.krate.types.get(Self::expr_ty(body, operand)) == Some(&Type::String)
                    && !this.is_unproven_read(body, operand)
            };
            if present_string(self, rhs) {
                self.take_unproven_read(body, lhs);
            }
            if present_string(self, lhs) {
                self.take_unproven_read(body, rhs);
            }
        }
        let (mut lhs, mut rhs) = self.null_absent_concat_operands(op, lhs, rhs, binary, body);
        if self.binary_operands_are_numeric(op, lhs, rhs, body) {
            // `m.get(k)! + 1` is `NaN` for an absent number.
            for operand in [&mut lhs, &mut rhs] {
                if self.ctx.krate.types.get(Self::expr_ty(body, *operand)) == Some(&Type::Float) {
                    *operand = self.absence_kept(*operand, body);
                    *operand = self.erased_number_operand(*operand, body);
                }
            }
            lhs = self.number_operand_of_read(lhs, body);
            rhs = self.number_operand_of_read(rhs, body);
            if op != BinOp::Add {
                (lhs, rhs) = self.numeric_primitive_operands(op, lhs, rhs, body);
            }
        }
        (lhs, rhs)
    }

    /// Whether `op` applies JavaScript's `ToNumber` to both of its operands:
    /// every arithmetic, bitwise, shift and relational operator, and `+`
    /// when neither side may be a string (otherwise `+` concatenates).
    pub(in crate::lowering) fn binary_operands_are_numeric(
        &self,
        op: BinOp,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        body: &Body,
    ) -> bool {
        match op {
            BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Rem
            | BinOp::Shl
            | BinOp::Shr
            | BinOp::UShr
            | BinOp::BitAnd
            | BinOp::BitOr
            | BinOp::BitXor
            | BinOp::Lt
            | BinOp::Lte
            | BinOp::Gt
            | BinOp::Gte => true,
            BinOp::Add => [lhs, rhs].into_iter().all(|operand| {
                let ty = Self::expr_ty(body, operand);
                let (present, ..) =
                    smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
                matches!(self.ctx.krate.types.get(present), Some(Type::Float))
            }),
            _ => false,
        }
    }

    /// `operand`, a member of an erased value asserted to be a `number`
    /// (`(x as { length: number }).length + 1`), without the check that it is
    /// there: converting the erased value makes a missing one `NaN`.
    fn erased_number_operand(
        &self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let read = self.asserted_value(body, operand);
        if read == operand {
            return operand;
        }
        let ty = Self::expr_ty(body, operand);
        let span = Self::body_expr_span(body, operand);
        body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: read,
                target: ty,
            },
            ty,
            span,
        })
    }

    /// An operand of a numeric operator whose value is a `number` that may be
    /// absent, converted the way JavaScript's `ToNumber` converts it:
    /// `undefined` is `NaN` (`undefined + 1`, `undefined * 2` and `undefined <
    /// 3` are `NaN`, `NaN` and `false`), and `null` is `0`.
    ///
    /// TypeScript rejects arithmetic on a `number | undefined` it can see, so
    /// such an operand is a value the checker types `number` that can still
    /// be `undefined` at run time: a static field declared without an
    /// initializer, read before its first write (`static n: number;` then
    /// `Box.n + 1`). Any other operand is returned unchanged; an operand that
    /// is present converts to itself.
    pub(in crate::lowering) fn optional_number_operand(
        &self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        Self::optional_number_operand_in(&self.ctx.krate.types, operand, body)
    }

    /// [`Self::optional_number_operand`] for an operand that may be an
    /// unproven read of a module binding (`Self::module_global_read`): the
    /// conversion is JavaScript's `ToNumber(undefined)`, which handles the
    /// absent value as Node does, so the read is no longer pending.
    pub(in crate::lowering) fn number_operand_of_read(
        &mut self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let converted = self.optional_number_operand(operand, body);
        if converted != operand {
            self.take_unproven_read(body, operand);
        }
        converted
    }

    /// [`Self::optional_number_operand`] over the type table alone, for a
    /// caller that holds other parts of the builder borrowed.
    pub(in crate::lowering) fn optional_number_operand_in(
        types: &smelt_hir::TypeInterner,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, operand);
        let (present, ..) = smelt_hir::type_normalize::peel_optional(types, ty);
        if present == ty || !matches!(types.get(present), Some(Type::Float)) {
            return operand;
        }
        let Some(span) = body.expr_at(operand).map(|expr| expr.span) else {
            return operand;
        };
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand,
            },
            ty: present,
            span,
        })
    }

    /// The operand of a unary `-` or `~`, at the type the operator answers: a
    /// `bigint` stays one and everything else is a `number`, as `ToNumeric`
    /// converts it (`-"3"`, `-true`, `~date`).
    ///
    /// A value that may be absent by its type is present here, or TypeScript
    /// would not allow the operator: `r.value` after `!r.done`, a field after
    /// its test.
    /// An erased value keeps its type, since only the run time knows which of
    /// the two it is.
    pub(in crate::lowering) fn numeric_operand(
        &mut self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value = self.present_bigint_operand(operand, body);
        let ty = Self::expr_ty(body, value);
        let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let kind = self.ctx.krate.types.get(present);
        let converts = (present != ty
            || matches!(kind, Some(Type::Bool | Type::String | Type::Class { .. })))
            && (kind == Some(&Type::Bool) || self.is_date_constructor_arg_type(present));
        if !converts {
            return value;
        }
        let float = self.ctx.krate.types.intern(Type::Float);
        let span = self.operand_span(value, body);
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand: value,
            },
            ty: float,
            span,
        })
    }

    /// `operand` without the absence its type allows, when it may hold a
    /// `bigint`: an absent value has no `bigint` to convert to, and TypeScript
    /// lets an operator take only one that is present.
    fn present_bigint_operand(
        &self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, operand);
        let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        if present == ty || !self.type_may_hold_bigint(present) {
            return operand;
        }
        let span = self.operand_span(operand, body);
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: operand },
            ty: present,
            span,
        })
    }

    /// Lower one operand of a binary expression.
    ///
    /// `Number`, `String` and `Boolean` lower to conversion closures so they can
    /// be passed as callbacks, but a closure has no identity to compare. Compared
    /// with `===`/`==` they read as the interned builtin value that
    /// `value.constructor` also returns.
    pub(in crate::lowering) fn equality_operand(
        &mut self,
        op: BinOp,
        operand: &Expression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let comparing = matches!(
            op,
            BinOp::JsStrictEq | BinOp::JsStrictNotEq | BinOp::Eq | BinOp::NotEq
        );
        if comparing
            && let Some(host) = self.host_global(operand)
            && matches!(host.name(), "Number" | "String" | "Boolean")
        {
            let name = host.name().to_owned();
            let span = self.expression_span(operand);
            let ty = self.erase_at(ErasureReason::ByName, span, "global namespace");
            return Ok(body.push_expr(Expr {
                kind: ExprKind::BuiltinNamespace { name },
                ty,
                span,
            }));
        }
        let value = self.expression(operand, body)?;
        let relational = matches!(op, BinOp::Lt | BinOp::Lte | BinOp::Gt | BinOp::Gte);
        Ok(if comparing {
            self.inspected_value(body, value)
        } else if relational {
            self.asserted_value(body, value)
        } else {
            value
        })
    }

    /// The operands of `binary`, which computes `op`, before any conversion.
    ///
    /// An equality compares what its operands hold, whatever a test found there:
    /// a strict one the erased original of a narrowed local
    /// ([`Self::peel_narrowing_cast_for_identity`]), a loose one the declared
    /// type of a narrowed place, since `==` converts by the kinds that can meet.
    /// `===` is one operation for every kind, and `smelt_mir` widens its operands.
    pub(in crate::lowering) fn binary_operands(
        &mut self,
        op: BinOp,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let is_equality = matches!(
            op,
            BinOp::JsStrictEq | BinOp::JsStrictNotEq | BinOp::Eq | BinOp::NotEq
        );
        let lhs = self.equality_operand(op, &binary.left, body)?;
        let rhs = self.equality_operand(op, &binary.right, body)?;
        let (lhs, rhs) = if is_equality {
            (
                self.compared_with_function(lhs, rhs, body),
                self.compared_with_function(rhs, lhs, body),
            )
        } else {
            (lhs, rhs)
        };
        Ok(match op {
            BinOp::JsStrictEq | BinOp::JsStrictNotEq => (
                self.peel_narrowing_cast_for_identity(body, lhs),
                self.peel_narrowing_cast_for_identity(body, rhs),
            ),
            BinOp::Eq | BinOp::NotEq => (body.unnarrowed(lhs), body.unnarrowed(rhs)),
            _ => (lhs, rhs),
        })
    }

    /// Peel a narrowing [`ExprKind::UnknownCast`] off a strict-equality operand.
    ///
    /// A `typeof`/`instanceof` guard narrows an erased local to a concrete type
    /// via an `UnknownCast` whose inner value is still an erased `SmeltUnknown`.
    /// For a bare `===`/`!==` operand the narrowed concrete type is discarded
    /// anyway (the comparison lowers through `js_strict_eq` on the erased
    /// representation), and materializing the concrete shape can re-wrap the
    /// value through an adapter that breaks JS reference identity (a function
    /// becomes a fresh `Rc`, so `f === f` is `false`). Returning the pre-cast
    /// erased value keeps the comparison on the untouched original. Only peels
    /// when the inner value is genuinely erased, so ordinary casts are left
    /// intact.
    pub(in crate::lowering) fn peel_narrowing_cast_for_identity(
        &self,
        body: &mut Body,
        expr: smelt_hir::ExprId,
    ) -> smelt_hir::ExprId {
        let Some(Expr {
            kind: ExprKind::UnknownCast { value, .. },
            span,
            ..
        }) = body.expr_at(expr)
        else {
            return expr;
        };
        let inner = *value;
        let cast_span = *span;
        // The narrowing cast rewraps a `Local` read at the narrowed type; recover
        // the local and re-read it at its erased base type so the comparison sees
        // the untouched original `SmeltUnknown`.
        let Some(Expr {
            kind: ExprKind::Local(local),
            ..
        }) = body.expr_at(inner)
        else {
            return expr;
        };
        let source_local = *local;
        let base_ty = Self::local_ty(body, source_local);
        if matches!(
            self.ctx.krate.types.get(base_ty),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Mapped(_))
        ) {
            return body.push_expr(Expr {
                kind: ExprKind::Local(source_local),
                ty: base_ty,
                span: cast_span,
            });
        }
        expr
    }

    /// Lower a TypeScript non-null assertion while preserving the narrowed type.
    pub(in crate::lowering) fn non_null_assertion_expression(
        &mut self,
        expression: &Expression<'_>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression(expression, body)?;
        Ok(self.non_null_assertion_value(value, span, body))
    }

    /// Apply non-null assertion narrowing to an already-lowered expression.
    pub(in crate::lowering) fn non_null_assertion_value(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value_ty = Self::expr_ty(body, value);
        self.note_asserted_read(value, body);
        let Some(non_null_ty) = self.non_nullish_type(value_ty) else {
            return value;
        };
        // `record[key]!` evaluates to `undefined` for a missing key: `!` is
        // type-only, and the later use decides (`lowering::record_reads`).
        if non_null_ty == value_ty || self.record_read_may_miss(body, value) {
            return value;
        }
        // So is a union that can be absent although no type says so.
        if self.holds_an_unchecked_absence(body, value) {
            return value;
        }
        // The same for any value the source tests.
        if self.keeps_tested_absence(span, non_null_ty) {
            self.note_asserted_present(value, body);
            return value;
        }
        let asserted = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty: non_null_ty,
            span,
        });
        self.note_asserted_present(asserted, body);
        self.require_asserted(asserted, body);
        asserted
    }

    /// Fold a `"<key>" in <global-alias>` feature probe to a literal.
    ///
    /// The receiver must be a recognized global alias (bare `globalThis` /
    /// `global` / `self`, or a local known to alias the global object) and the key
    /// must be a string literal — a dynamic key is on the erasure denylist and
    /// stays a runtime check. The presence answer is derived from the
    /// recognition registries via [`smelt_stdlib::global_member_presence`], so an
    /// unmodeled key (`Unknown`) is *not* folded: it returns `None` and falls
    /// through to ordinary lowering instead of guessing.
    pub(in crate::lowering) fn global_contains_key_probe(
        &mut self,
        key: &Expression<'_>,
        receiver: &Expression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        if !self.expr_is_global_alias(receiver) {
            return None;
        }
        let Expression::StringLiteral(key_lit) = key else {
            return None;
        };
        let presence = smelt_stdlib::global_member_presence(&js_str_text(key_lit.value));
        let value = match presence {
            smelt_stdlib::GlobalPresence::Present => true,
            smelt_stdlib::GlobalPresence::Absent => false,
            // `Unknown` (and any future undecided presence) must not fold.
            _ => return None,
        };
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        Some(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(value)),
            ty: bool_ty,
            span: self.span(key.span().start, receiver.span().end.max(key.span().end)),
        }))
    }

    /// Lower JavaScript `key in object` checks for dictionaries and static objects.
    ///
    /// Static object constants are often erased to reusable metadata before a
    /// function body is lowered. For those, membership is a pure key-set test,
    /// so emitting string equality checks keeps the generated Rust independent
    /// from a runtime object allocation.
    /// Lower `void operand`: evaluate the operand for its effects, then yield
    /// `undefined`.
    ///
    /// The operand is not optional in JavaScript: `void handle(req, res)` is
    /// the idiom for starting a promise and deliberately discarding it, and
    /// `void` is only about the RESULT. Answering the literal without lowering
    /// the operand dropped the call, so a `node:http` handler written that
    /// way never answered a single request. The operand runs as an expression
    /// statement of a block evaluated where the `void` is; `result` is the
    /// literal the caller's context spells `undefined` with.
    pub(in crate::lowering) fn void_expression(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
        body: &mut Body,
        result: Literal,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // The operand runs where `void` is evaluated (`lower_in_place`), not
        // ahead of the enclosing statement's earlier operands.
        let span = self.span(unary.span.start, unary.span.end);
        self.lower_in_place(body, span, |this, body| {
            let operand = this.expression(&unary.argument, body)?;
            let operand = this.inspected_value(body, operand);
            this.push_stmt_to_sink(body, Stmt::Expr(operand));
            let ty = this.ctx.krate.types.intern(Type::UNDEFINED);
            Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(result),
                ty,
                span,
            }))
        })
    }

    pub(in crate::lowering) fn in_expression(
        &mut self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(binary.span.start, binary.span.end);
        self.key_in_expression(&binary.left, &binary.right, span, body)
    }

    /// `value` as the untyped value it is, when its type says that such a value may
    /// also be absent: an untyped value is `undefined` or `null` by itself.
    pub(in crate::lowering) fn bare_untyped_value(
        &self,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let types = &self.ctx.krate.types;
        let ty = Self::expr_ty(body, value);
        let (present, ..) = smelt_hir::type_normalize::peel_optional(types, ty);
        if present == ty || types.get(present) != Some(&Type::Unknown) {
            return value;
        }
        let span = self.operand_span(value, body);
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty: present,
            span,
        })
    }

    /// The right operand of `in`, read as present when its type is an
    /// optional class, union or record.
    ///
    /// The checker accepts `in` only on an operand it narrowed to an object
    /// (`this.#ctx && "respondWith" in this.#ctx`), and JavaScript throws a
    /// `TypeError` on an absent one. Reading the value itself keeps the test
    /// on its declared shape, where the optional would erase it.
    fn present_in_receiver(
        &self,
        receiver: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let types = &self.ctx.krate.types;
        let Some(&Type::Optional(inner, _)) = types.get(Self::expr_ty(body, receiver)) else {
            return receiver;
        };
        if !matches!(
            types.get(inner),
            Some(Type::Class { .. } | Type::Union(_) | Type::Dict(..))
        ) {
            return receiver;
        }
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: receiver },
            ty: inner,
            span,
        })
    }

    /// Lower `key in receiver`: whether `receiver` (or its prototype chain) has
    /// the property `key`. Shared by the `in` operator and `Reflect.has`.
    pub(in crate::lowering) fn key_in_expression(
        &mut self,
        key_expr: &Expression<'_>,
        receiver_expr: &Expression<'_>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let string_ty = self.ctx.krate.types.intern(Type::String);

        if let Some(expr) = self.global_contains_key_probe(key_expr, receiver_expr, body) {
            return Ok(expr);
        }

        // A `<key> in <global-alias>` membership test that the registry-derived
        // probe above could not fold (an unknown/undecided member, or a
        // non-literal key) must stay an honest blocker. The global object
        // resolves to a marker host-object value (see
        // `global_object_value_expression`), so without this guard the test
        // would silently evaluate against the empty marker record and answer
        // `false` for members the real global actually has. Presence of the
        // global object as a value does not make its full key set known. A
        // variable the program itself says it puts there is there only then,
        // so for its name the shared object has the answer.
        let names_declared = matches!(key_expr, Expression::StringLiteral(key)
            if self.names_declared_member(&js_str_text(key.value)));
        if self.expr_is_global_alias(receiver_expr) && !names_declared {
            return Err(SmeltError::unsupported(
                span,
                "`in` on the global object is only lowered for registry-decidable string-literal keys",
            ));
        }

        // The module's object constant only when the name IS it: a parameter
        // or local of the same name shadows it (`function has(r, k) { return
        // k in r; }` beside a module `const r = {}`).
        if let Expression::Identifier(receiver_ident) = &receiver_expr
            && !matches!(
                self.resolve_value(receiver_ident.name.as_str()),
                ValueBinding::Local(_)
            )
            && !self.binding_may_change(receiver_ident.name.as_str())
            && let Some(object_const) = self.consts.object(receiver_ident.name.as_str()).cloned()
        {
            let mut key = self.expression(key_expr, body)?;
            if Self::expr_ty(body, key) != string_ty {
                key = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: key },
                    ty: string_ty,
                    span: self.span(key_expr.span().start, key_expr.span().end),
                });
            }
            let mut condition = None;
            for entry in object_const.entries {
                let rhs = body.push_expr(Expr {
                    kind: ExprKind::Literal(entry.key_literal()),
                    ty: string_ty,
                    span,
                });
                let equals_key = body.push_expr(Expr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Eq,
                        lhs: key,
                        rhs,
                    },
                    ty: bool_ty,
                    span,
                });
                condition = Some(condition.map_or(equals_key, |previous| {
                    body.push_expr(Expr {
                        kind: ExprKind::BinOp {
                            op: BinOp::Or,
                            lhs: previous,
                            rhs: equals_key,
                        },
                        ty: bool_ty,
                        span,
                    })
                }));
            }
            return Ok(condition.unwrap_or_else(|| {
                body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(false)),
                    ty: bool_ty,
                    span,
                })
            }));
        }

        let receiver = self.expression(receiver_expr, body)?;
        let receiver = self.inspected_value(body, receiver);
        let key_value = self.expression(key_expr, body)?;
        let mut key = self.bare_untyped_value(key_value, body);
        let receiver = self.bare_untyped_value(receiver, body);
        let receiver = self.present_in_receiver(receiver, span, body);
        let mut receiver = self.keyed_receiver(receiver, None, body)?;
        receiver = self.object_behind_handle(receiver, span, body);
        let receiver_ty = Self::expr_ty(body, receiver);
        // An iterator result's own properties are fixed by the protocol, so a
        // literal key is answered without erasing the typed result.
        if matches!(
            self.ctx.krate.types.get(receiver_ty),
            Some(Type::GeneratorResult { .. })
        ) && let Expression::StringLiteral(name) = &key_expr
        {
            let present = name.value == "done" || name.value == "value";
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(present)),
                ty: bool_ty,
                span,
            }));
        }
        // Every array owns `length`, so `"length" in list` is true whatever the
        // elements are. Answering it here keeps the list typed: the dynamic
        // test below erases the receiver, and with it a generic element type
        // (`<T>(items: ArrayLike<T> | Iterable<T>) => "length" in items ? ..`).
        // Only a local receiver is folded, so no evaluation is dropped.
        if matches!(
            self.ctx.krate.types.get(receiver_ty),
            Some(Type::List(_) | Type::Tuple(_))
        ) && matches!(&key_expr, Expression::StringLiteral(name) if name.value == "length")
            && matches!(
                usize::try_from(receiver.0)
                    .ok()
                    .and_then(|index| body.exprs.get(index))
                    .map(|node| &node.kind),
                Some(ExprKind::Local(_))
            )
        {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(true)),
                ty: bool_ty,
                span,
            }));
        }
        // `"field" in unionLocal` over a union of concrete member shapes can be
        // answered by a static discriminant test in codegen rather than erasing
        // the value into a runtime object map. Keeping the receiver at its union
        // type lets `dict_contains_key_expr` emit `matches!(x, Union::Mi(_) ..)`
        // for the arms that carry `field`. This only fires for a string-literal
        // key; dynamic keys stay on the erased path below. Nullish/dynamic
        // boundaries are untouched because concrete-union eligibility (checked in
        // codegen) excludes `Optional`/`unknown` members.
        //
        // A single CLASS receiver is the one-arm case of the same rule: its
        // declared instance surface (fields, methods, accessors, inherited
        // members, or a host class's spec surface) answers the test
        // statically. Erasing it first lost everything but the data fields,
        // so `'method' in instance` answered `false`. An element of a typed array is
        // no declared member: how many it has is asked at run time.
        let names_element =
            |name: &str| self.is_typed_array_type(receiver_ty) && name.parse::<f64>().is_ok();
        if matches!(
            self.ctx.krate.types.get(receiver_ty),
            Some(Type::Union(_) | Type::Class { .. })
        ) && matches!(&key_expr, Expression::StringLiteral(name)
            if !names_element(&js_str_text(name.value)))
        {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::DictContainsKey {
                    dict: receiver,
                    key,
                    lookup: PropertyLookup::PrototypeChain,
                },
                ty: bool_ty,
                span,
            }));
        }
        let Some(Type::Dict(receiver_key_ty, _)) = self.ctx.krate.types.get(receiver_ty) else {
            if self.ctx.krate.types.get(receiver_ty) == Some(&Type::Unknown)
                || self.erased_or_union_surface(receiver_ty)
                || matches!(
                    self.ctx.krate.types.get(receiver_ty),
                    // A union of concrete members (`string | string[]` after a
                    // typeof guard Smelt's erased locals do not re-type) is a
                    // dynamic surface for `in` just like an erased union.
                    // A function value answers `in` from its own
                    // properties (`prototype` on a constructor, `name`,
                    // `length`, expandos), which its erased form carries.
                    Some(
                        Type::TypeParam { .. }
                            | Type::Mapped(_)
                            | Type::Function(_)
                            | Type::Class { .. }
                            | Type::List(_)
                            | Type::Tuple(_)
                            | Type::String
                            | Type::Union(_)
                            | Type::GeneratorResult { .. }
                    )
                )
            {
                let receiver = if self.ctx.krate.types.get(receiver_ty) == Some(&Type::Unknown) {
                    receiver
                } else {
                    let ty = self.erase_with(ErasureReason::DynamicOperator, "in");
                    body.push_expr(Expr {
                        kind: ExprKind::TypeAssert { value: receiver },
                        ty,
                        span,
                    })
                };
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::DictContainsKey {
                        dict: receiver,
                        key,
                        lookup: PropertyLookup::PrototypeChain,
                    },
                    ty: bool_ty,
                    span,
                }));
            }
            return Err(SmeltError::unsupported(
                span,
                "`in` checks require a static object, record, map, or unknown receiver",
            ));
        };
        let key_ty = *receiver_key_ty;
        // A property-key record takes any key; codegen applies `ToPropertyKey`.
        if matches!(self.ctx.krate.types.get(key_ty), Some(Type::PropKey)) {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::DictContainsKey {
                    dict: receiver,
                    key,
                    lookup: PropertyLookup::PrototypeChain,
                },
                ty: bool_ty,
                span,
            }));
        }
        if Self::expr_ty(body, key) != key_ty
            && self.is_string_compatible_type(Self::expr_ty(body, key))
        {
            key = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: key },
                ty: key_ty,
                span,
            });
        }
        // A number names a record's property by its text (`7 in r`).
        let names_property = self.ctx.krate.types.get(key_ty) == Some(&Type::String)
            && self.is_numeric_like_type(Self::expr_ty(body, key));
        if Self::expr_ty(body, key) != key_ty && !names_property {
            return Err(SmeltError::unsupported(
                span,
                "`in` check key must match the record or map key type",
            ));
        }
        Ok(body.push_expr(Expr {
            kind: ExprKind::DictContainsKey {
                dict: receiver,
                key,
                lookup: PropertyLookup::PrototypeChain,
            },
            ty: bool_ty,
            span,
        }))
    }

    /// Lower `+value`: the number JavaScript converts `value` to, as
    /// `Number(value)` does.
    pub(in crate::lowering) fn unary_plus(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let operand = self.expression(&unary.argument, body)?;
        let span = self.span(unary.span.start, unary.span.end);
        let operand = self.numeric_primitive_operand(operand, span, body);
        let operand_ty = Self::expr_ty(body, operand);
        // `+m.get(k)!` is not what the assertion is about, which may be absent.
        let is_asserted = matches!(
            body.expression(operand).map(|own| &own.kind),
            Some(ExprKind::TypeAssert { .. })
        );
        if self.is_numeric_like_type(operand_ty) && !is_asserted {
            self.note_number(operand, operand, smelt_hir::ValueQuestion::Number, body);
            return Ok(operand);
        }
        if !self.primitive_cast_accepts_operand(PrimitiveCastOp::ToJsNumber, operand_ty) {
            return Err(SmeltError::unsupported(
                span,
                "unary plus of a value that has no number",
            ));
        }
        let ty = self.ctx.krate.types.intern(Type::Float);
        let answer = body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand,
            },
            ty,
            span,
        });
        self.note_number(answer, operand, smelt_hir::ValueQuestion::Number, body);
        Ok(answer)
    }

    /// Lower a unary expression.
    pub(in crate::lowering) fn unary_expression(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if unary.operator == UnaryOperator::Delete {
            return self.delete_unary_expression(unary, body);
        }
        if unary.operator == UnaryOperator::Typeof {
            return self.typeof_expression(unary, body);
        }
        if unary.operator == UnaryOperator::Void {
            return self.void_expression(unary, body, Literal::Undefined);
        }
        let op = match unary.operator {
            UnaryOperator::LogicalNot => UnaryOp::Not,
            UnaryOperator::UnaryNegation => UnaryOp::Neg,
            UnaryOperator::UnaryPlus => return self.unary_plus(unary, body),
            UnaryOperator::BitwiseNot => return self.bitwise_not_expression(unary, body),
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(unary.span.start, unary.span.end),
                    format!("unary operator is not lowered yet: {:?}", unary.operator),
                ));
            }
        };
        // `!(a && b)` observes only the TRUTHINESS of the logical operand,
        // which distributes over `&&`/`||`: lower it as a condition (a
        // boolean) rather than as the operand-selecting value, whose type is
        // the union of both operands and erases when they differ.
        if matches!(op, UnaryOp::Not)
            && matches!(
                peel(&unary.argument, Wrappers::Parens),
                Expression::LogicalExpression(_)
            )
        {
            let operand = self.condition_expression(&unary.argument, body)?;
            let ty = self.ctx.krate.types.intern(Type::Bool);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::UnaryOp { op, operand },
                ty,
                span: self.span(unary.span.start, unary.span.end),
            }));
        }
        let operand = self.expression(&unary.argument, body)?;
        if matches!(op, UnaryOp::Not)
            && let Some(absent) =
                self.absent_length(operand, self.span(unary.span.start, unary.span.end), body)
        {
            return Ok(absent);
        }
        let negated = operand;
        let mut tested = None;
        let operand = if matches!(op, UnaryOp::Not) {
            let operand = body.unnarrowed(operand);
            let operand = self.inspected_value(body, operand);
            tested = Some(operand);
            let span = self.span(unary.argument.span().start, unary.argument.span().end);
            self.optional_known_date_presence_condition(operand, span, body)
                .or_else(|| self.keyed_read_presence_condition(operand, span, body))
                .unwrap_or(operand)
        } else {
            self.negated_operand(operand, body)
        };
        let ty = match op {
            UnaryOp::Not => self.ctx.krate.types.intern(Type::Bool),
            UnaryOp::Neg => Self::expr_ty(body, operand),
        };
        let answer = body.push_expr(Expr {
            kind: ExprKind::UnaryOp { op, operand },
            ty,
            span: self.span(unary.span.start, unary.span.end),
        });
        if let Some(value) = tested {
            Self::note_falsehood(answer, value, body);
        } else {
            self.note_number(answer, negated, smelt_hir::ValueQuestion::Negates, body);
        }
        Ok(answer)
    }

    /// Notes that `answer` says by the type of `value` whether it is false.
    pub(in crate::lowering) fn note_falsehood(
        answer: smelt_hir::ExprId,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) {
        let truth = smelt_hir::TypedAnswer::new(value, smelt_hir::ValueQuestion::Truth);
        body.note_typed_answer(answer, truth.negated_if(true));
    }

    /// The key of a list slot as a number: a `for..in` key is its text.
    fn list_slot_number(
        &mut self,
        key: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, key);
        if matches!(self.ctx.krate.types.get(ty), Some(Type::Float)) {
            return key;
        }
        let float = self.ctx.krate.types.intern(Type::Float);
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::NumberOfAny,
                operand: key,
            },
            ty: float,
            span,
        })
    }

    /// Lower JavaScript `delete object[key]` to the removal of a dictionary key
    /// or, for a list, to an emptied slot ([`ExprKind::ListVacate`]).
    pub(in crate::lowering) fn delete_unary_expression(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let (object, key) = match &unary.argument {
            Expression::ComputedMemberExpression(member) => {
                (&member.object, DeletedKey::Computed(&member.expression))
            }
            Expression::StaticMemberExpression(member) => {
                (&member.object, DeletedKey::Named(&member.property))
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::ComputedMemberExpression(member) => {
                    (&member.object, DeletedKey::Computed(&member.expression))
                }
                ChainElement::StaticMemberExpression(member) => {
                    (&member.object, DeletedKey::Named(&member.property))
                }
                _ => return Err(self.undeletable(&unary.argument)),
            },
            _ => return Err(self.undeletable(&unary.argument)),
        };
        if !matches!(unary.argument, Expression::ChainExpression(_)) {
            return self.delete_key(object, key, unary.span, body);
        }
        // A chain that ended deletes nothing, and `delete` answers `true`.
        let deleted = self.where_link_present(object, unary.span, body, |this, arena| {
            this.delete_key(object, key, unary.span, arena)
        })?;
        let Some(deleted) = deleted else {
            return self.delete_key(object, key, unary.span, body);
        };
        let ty = self.ctx.krate.types.intern(Type::Bool);
        let kept = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(false)),
            ty,
            span: self.span(unary.span.start, unary.span.end),
        });
        Ok(self.comparison_expr(BinOp::NotEq, deleted, kept, unary.span, body))
    }

    /// `value`, or the object it is a handle on: what an error owns belongs to the
    /// error, not to its class.
    fn object_behind_handle(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if !self.is_object_handle(Self::expr_ty(body, value)) {
            return value;
        }
        // not a new erasure: it is the object the error is
        let ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        body.push_expr(Expr {
            kind: ExprKind::UnknownCast { value, target: ty },
            ty,
            span,
        })
    }

    /// The error for a `delete` of anything but a property.
    fn undeletable(&self, argument: &Expression<'_>) -> SmeltError {
        SmeltError::unsupported(
            self.span(argument.span().start, argument.span().end),
            "delete is only lowered for object keys",
        )
    }

    /// Remove `key` from the value of `object`, evaluated in that order.
    fn delete_key(
        &mut self,
        object: &Expression<'_>,
        key: DeletedKey<'_, '_>,
        source_span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let dict = self.expression(object, body)?;
        let dict = self.keyed_receiver(dict, None, body)?;
        let span = self.span(source_span.start, source_span.end);
        let dict = self.object_behind_handle(dict, span, body);
        let key = match key {
            DeletedKey::Computed(expression) => self.expression(expression, body)?,
            DeletedKey::Named(property) => {
                let ty = self.ctx.krate.types.intern(Type::String);
                body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(property.name.to_string())),
                    ty,
                    span: self.span(property.span.start, property.span.end),
                })
            }
        };
        let throws = self.delete_throws(source_span);
        Ok(self.delete_key_of((dict, key), throws, span, body))
    }

    /// Whether the `delete` at `span` throws for a property that stays, as strict
    /// code does.
    pub(in crate::lowering) fn delete_throws(&self, span: oxc::span::Span) -> bool {
        self.ctx
            .module_graph
            .module(&self.module_key)
            .is_none_or(|module| module.is_strict_at(span))
    }

    /// Remove `key` from `dict`, both evaluated. With `throws`, a property that stays
    /// is the `TypeError` it is under `delete`.
    pub(in crate::lowering) fn delete_key_of(
        &mut self,
        (dict, key): (smelt_hir::ExprId, smelt_hir::ExprId),
        throws: bool,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = self.ctx.krate.types.intern(Type::Bool);
        let held = self.ctx.krate.types.get(Self::expr_ty(body, dict));
        // Every property of a dictionary or of a record of a known type can go.
        let throws = throws && !matches!(held, Some(Type::Dict(..) | Type::Class { .. }));
        let kind = if matches!(held, Some(Type::List(_))) {
            ExprKind::ListVacate {
                list: dict,
                index: self.list_slot_number(key, span, body),
            }
        } else {
            ExprKind::DictRemoveKey { dict, key, throws }
        };
        body.push_expr(Expr { kind, ty, span })
    }

    /// Lower a static member access expression.
    pub(in crate::lowering) fn namespace_member_expression(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some((namespace, member_name)) = self.namespace_member_name(member) else {
            return Ok(None);
        };
        self.namespace_member_read(&namespace, member_name, member.span, body)
            .map(Some)
    }

    /// Read the export `member_name` of the namespace, or the member of the
    /// object of functions, that `namespace` names here.
    pub(in crate::lowering) fn namespace_member_read(
        &mut self,
        namespace: &str,
        member_name: &str,
        place: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(place.start, place.end);
        let qualified = format!("{namespace}.{member_name}");
        // A class or an enum is the value its own name reads, and so is a
        // namespace nested in this one (`M.Shown`), as an import of it is.
        if self.names_import_namespace(&qualified)
            || matches!(
                self.resolve_value(&qualified),
                ValueBinding::Class | ValueBinding::Enum(_)
            )
        {
            return self.identifier_expression(&qualified, place.start, place.end, body);
        }
        if let Some(value) = self.consts.literal(&qualified).cloned() {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(value.literal),
                ty: value.ty,
                span,
            }));
        }
        // A member read is the binding's one value, as a read of its own name
        // is: an object is the same object at every read.
        if let Some(value) = self.consts.object(&qualified).cloned() {
            return self.object_const_value_read(&qualified, &value, place.start, place.end, body);
        }
        let item = self
            .object_namespaces
            .get(namespace)
            .and_then(|members| members.get(member_name))
            .copied()
            .or_else(|| self.items.get(&qualified).copied());
        let Some(item) = item else {
            if self.names_import_namespace(namespace) {
                let ty = self.erase_with(ErasureReason::UntypedPackage, "namespace member");
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty,
                    span,
                }));
            }
            return Err(SmeltError::unsupported(
                span,
                format!("namespace import has no exported member `{member_name}`"),
            ));
        };
        match self.item_ref(item).clone() {
            Item::Function(_) => {
                self.item_function_closure_expression(item, place.start, place.end, body)
            }
            Item::Const(const_item) => self.const_item_value_read(
                &qualified,
                item,
                &const_item,
                place.start,
                place.end,
                body,
            ),
            // A module-level binding with a computed value (`export const string =
            // chainable(..)`) is read through its global, as a named import of it is.
            Item::MutableGlobal(global) => Ok(self.module_global_read(item, global.ty, span, body)),
            _ => {
                let ty = self.item_expr_type(item, span)?;
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Item(item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                    ty,
                    span,
                }))
            }
        }
    }

    /// Lower JavaScript `typeof value` to a string result when used as a value.
    pub(in crate::lowering) fn typeof_expression(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // `crypto` is a registry namespace (`smelt_stdlib::GLOBAL_NAMESPACES`), so
        // the operand lowers to a present object and `typeof` reports `"object"`
        // through the ordinary rule below, like `Math` and `JSON`.
        // A bare `typeof Blob` (or `Date`, `Uint8Array`, `parseInt`) references
        // a host constructor or global function, which is a function value in
        // JavaScript. Only a name that RESOLVES to the host qualifies: a
        // parameter named `Date` is the parameter. (The `typeof
        // Blob === 'undefined'` support-guard comparison is folded earlier in
        // `unknown_typeof_comparison`.)
        if let Some(host) = self.host_global(&unary.argument)
            && smelt_stdlib::is_global_function_value(host.name())
        {
            let ty = self.ctx.krate.types.intern(Type::String);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String("function".to_owned())),
                ty,
                span: self.span(unary.span.start, unary.span.end),
            }));
        }
        // A CLASS REFERENCE is a function value in JavaScript: `typeof Foo` is
        // `"function"` for `class Foo {}` exactly as it is for `Blob` above,
        // while `typeof new Foo()` is `"object"`. HIR types both the class and
        // its instances as `Type::Class`, so the distinction has to come from
        // the operand's SPELLING — a name bound to a class in this module,
        // not shadowed by a local. Folding to the instance answer said
        // `typeof Foo === "object"`, and a `typeof X === "function"` guard over
        // a class value took its no-constructor branch.
        if let Some(path) = self.module_binding_path(&unary.argument)
            && !self.scope.is_bound(&path)
            && self.classes.is_known(&path)
        {
            let ty = self.ctx.krate.types.intern(Type::String);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String("function".to_owned())),
                ty,
                span: self.span(unary.span.start, unary.span.end),
            }));
        }
        // The `null` literal is an object to `typeof`.
        if matches!(
            peel(&unary.argument, Wrappers::Parens),
            Expression::NullLiteral(_)
        ) {
            let ty = self.ctx.krate.types.intern(Type::String);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String("object".to_owned())),
                ty,
                span: self.span(unary.span.start, unary.span.end),
            }));
        }
        let operand = self.expression(&unary.argument, body)?;
        // `typeof` asks what the place holds now, whatever a test found there.
        let operand = body.unnarrowed(operand);
        let operand = self.inspected_value(body, operand);
        // `typeof null` is `"object"`, where the storage's one absent case
        // reads as `undefined` (`lowering::null_absent`).
        let argument_span = unary.argument.span();
        if let Some(null_aware) =
            self.null_absent_typeof(operand, argument_span.start, argument_span.end, body)
        {
            return Ok(null_aware);
        }
        let operand_ty = Self::expr_ty(body, operand);
        let ty = self.ctx.krate.types.intern(Type::String);
        // A keyed record read is retyped to the lookup it is
        // (`Self::keyed_read_as_lookup`), and `typeof` is taken of that value.
        if self.keyed_read_as_lookup(operand, body) || self.unset_read_as_optional(operand, body) {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::TypeofValue { value: operand },
                ty,
                span: self.span(unary.span.start, unary.span.end),
            }));
        }
        // When the operand has no statically-known `typeof` spelling (erased
        // `unknown`/`any`, unions, type params, futures — everything
        // `typeof_type_name` returns `None` for), the JavaScript `typeof` must be
        // computed at runtime by inspecting the value's tag. Folding to a literal
        // here would make `typeof a === typeof b` fold to `"object" == "object"`
        // and the primitive arms of `switch (typeof a)` dead (see es-toolkit
        // `isEqualWith`). Only fold when the type pins a single spelling.
        if let Some(kind) = self.typeof_type_name(operand_ty) {
            // Naming the type does not make the operand's effects go away.
            let name = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(kind.to_owned())),
                ty,
                span: self.span(unary.span.start, unary.span.end),
            });
            let answer = Self::after_named_operand(operand, &unary.argument, name, body);
            body.note_typed_answer(
                answer,
                smelt_hir::TypedAnswer::new(operand, smelt_hir::ValueQuestion::Typeof),
            );
            return Ok(answer);
        }
        Ok(body.push_expr(Expr {
            kind: ExprKind::TypeofValue { value: operand },
            ty,
            span: self.span(unary.span.start, unary.span.end),
        }))
    }

    /// `answer`, what the type of a `typeof` operand already says, after the
    /// operand is evaluated where `answer` is: a call or a write in it still
    /// runs, and so does a getter it reads. A read that can run none is dropped
    /// where statements are lowered.
    pub(in crate::lowering) fn after_named_operand(
        operand: smelt_hir::ExprId,
        source: &Expression<'_>,
        answer: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let mut read = operand;
        while let Some(ExprKind::TypeAssert { value }) = body.expr_at(read).map(|expr| &expr.kind) {
            read = *value;
        }
        if body.expr_at(read).is_some_and(|value| {
            matches!(
                value.kind,
                ExprKind::Block(_) | ExprKind::Field { .. } | ExprKind::Index { .. }
            )
        }) || runs_code(source)
        {
            Self::after_evaluating(operand, answer, body)
        } else {
            answer
        }
    }

    /// `answer`, after `value` is evaluated for what it does.
    pub(in crate::lowering) fn after_evaluating(
        value: smelt_hir::ExprId,
        answer: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some((ty, span)) = body.expr_at(answer).map(|expr| (expr.ty, expr.span)) else {
            return answer;
        };
        let block = body.push_block(span);
        body.push_stmt_to_block(block, Stmt::Expr(value));
        body.blocks[block.0 as usize].tail = Some(answer);
        body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        })
    }

    /// Retype a keyed record read `operand` (`cache[i]` of a `Record<K, V>`
    /// whose `V` admits no `undefined`) to the lookup it is, `V | undefined`,
    /// for a `typeof` of it; `false` (and no change) for any other operand.
    ///
    /// TypeScript without `noUncheckedIndexedAccess` types the read as `V`,
    /// but a missing key reads `undefined`, and `typeof cache[i] ===
    /// "string"` is how a program asks which (Hono's `basePath` cache). Typed
    /// `V`, the read folded to `V`'s spelling for a missing key too, so the
    /// guard always held and read `V`'s default. This is the retyping
    /// `keyed_read_into_optional_slot` does for an optional slot.
    pub(in crate::lowering) fn keyed_read_as_lookup(
        &mut self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> bool {
        let operand_ty = Self::expr_ty(body, operand);
        let is_dynamic =
            self.typeof_type_name(operand_ty).is_none() && !self.may_be_a_class(operand_ty);
        if is_dynamic || self.is_nullishable_type(operand_ty) {
            return false;
        }
        let Some(ExprKind::Index { receiver, .. }) =
            body.expr_at(operand).map(|expr| expr.kind.clone())
        else {
            return false;
        };
        if !matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, receiver)),
            Some(Type::Dict(..))
        ) {
            return false;
        }
        let lookup_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Optional(operand_ty, smelt_hir::Absence::Undefined));
        if let Some(expr) = body.expr_at_mut(operand) {
            expr.ty = lookup_ty;
        }
        true
    }
}

/// The JavaScript value kinds a `==` operand's type can hold; see
/// [`ModuleBuilder::loose_equality_op`].
#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one independent flag per JavaScript value kind an operand may hold"
)]
struct ValueKinds {
    /// `number` (and Smelt's integer spellings of it).
    number: bool,
    /// `bigint`.
    bigint: bool,
    /// `string`.
    string: bool,
    /// `boolean`.
    boolean: bool,
    /// `symbol`: compared by identity, and `==` never converts one to
    /// another kind.
    symbol: bool,
    /// Objects, arrays, functions, promises: compared by reference.
    object: bool,
    /// `unknown`: any kind at all.
    any: bool,
    /// A type parameter: whatever its instantiation is.
    parameter: bool,
}

impl ValueKinds {
    /// How many distinct non-nullish kinds were seen.
    fn count(&self) -> usize {
        [
            self.number,
            self.bigint,
            self.string,
            self.boolean,
            self.symbol,
            self.object,
        ]
        .into_iter()
        .filter(|kind| *kind)
        .count()
    }
}

impl ModuleBuilder<'_> {
    /// What a source `==`/`!=` (`op`, [`BinOp::Eq`]/[`BinOp::NotEq`]) between
    /// values of `lhs` and `rhs` lowers to.
    ///
    /// ECMA-262 `IsLooselyEqual` between two values of one kind is that kind's
    /// strict equality, and `null`/`undefined` equal each other: so operands of
    /// one primitive kind keep [`BinOp::Eq`], whose typed comparisons are exactly
    /// that; optional ones are [`BinOp::JsStrictEq`], since [`BinOp::Eq`] compares
    /// the number inside an optional as a leaf (`NaN` equals `NaN`), or
    /// [`BinOp::JsLooseEq`] where a `null` can meet an `undefined`; operands that
    /// are only objects compare by reference, never field by field, under the
    /// same two operators; and operands
    /// that can hold different kinds (a union, `unknown`, a type parameter,
    /// `bigint` against `number`) get [`BinOp::JsLooseEq`], which converts
    /// across kinds at run time.
    pub(in crate::lowering) fn loose_equality_op(
        &self,
        op: BinOp,
        lhs: smelt_hir::TypeId,
        rhs: smelt_hir::TypeId,
    ) -> BinOp {
        let (same_kind, objects, crossing) = match op {
            BinOp::Eq => (BinOp::Eq, BinOp::JsStrictEq, BinOp::JsLooseEq),
            BinOp::NotEq => (BinOp::NotEq, BinOp::JsStrictNotEq, BinOp::JsLooseNotEq),
            _ => return op,
        };
        let mut kinds = ValueKinds::default();
        self.collect_value_kinds(lhs, &mut kinds, 0);
        self.collect_value_kinds(rhs, &mut kinds, 0);
        // `null` and `undefined` are loosely equal, so a test against either one
        // stays the presence test: a strict one tells them apart.
        let against_nullish = [lhs, rhs].iter().any(|ty| {
            self.ctx
                .krate
                .types
                .get(*ty)
                .is_some_and(Type::is_bare_absent)
        });
        if against_nullish && (kinds.parameter || (!kinds.any && kinds.count() < 2)) {
            return same_kind;
        }
        if kinds.any || kinds.parameter || kinds.count() > 1 {
            return crossing;
        }
        let types = &self.ctx.krate.types;
        let (left, left_undefined, left_null) =
            smelt_hir::type_normalize::peel_optional(types, lhs);
        let (right, right_undefined, right_null) =
            smelt_hir::type_normalize::peel_optional(types, rhs);
        // `===` tells the two absences apart, `==` does not.
        let absences_meet = (left_undefined && right_null) || (left_null && right_undefined);
        if kinds.object {
            return if absences_meet { crossing } else { objects };
        }
        let optional = left_undefined || left_null || right_undefined || right_null;
        if optional
            && left == right
            && matches!(
                types.get(left),
                Some(Type::Float | Type::BigInt | Type::String | Type::Bool)
            )
        {
            return if absences_meet { crossing } else { objects };
        }
        same_kind
    }

    /// Record the value kinds `ty` can hold into `kinds`.
    fn collect_value_kinds(&self, ty: smelt_hir::TypeId, kinds: &mut ValueKinds, depth: usize) {
        if depth > 16 {
            kinds.any = true;
            return;
        }
        match self.ctx.krate.types.get(ty) {
            Some(Type::Int | Type::PyInt | Type::Float | Type::FixedInt(_)) => kinds.number = true,
            Some(Type::BigInt) => kinds.bigint = true,
            Some(Type::String | Type::Variants(_) | Type::PyStr) => kinds.string = true,
            Some(Type::Bool) => kinds.boolean = true,
            Some(Type::Symbol) => kinds.symbol = true,
            // A property key is a string or a symbol.
            Some(Type::PropKey) => {
                kinds.string = true;
                kinds.symbol = true;
            }
            Some(Type::None(_) | Type::Never) => {}
            Some(Type::Optional(inner, _) | Type::Mapped(inner)) => {
                self.collect_value_kinds(*inner, kinds, depth + 1);
            }
            Some(Type::Union(members)) => {
                for member in members {
                    self.collect_value_kinds(*member, kinds, depth + 1);
                }
            }
            Some(Type::TypeParam { .. }) => kinds.parameter = true,
            Some(Type::Unknown | Type::PyValue) | None => kinds.any = true,
            // Not a value's type; the `unknown` it erases to holds any kind.
            Some(Type::IndexedAccess { .. }) => kinds.any = true,
            Some(
                Type::List(_)
                | Type::Set(_)
                | Type::Dict(_, _)
                | Type::JsMap(_, _)
                | Type::Tuple(_)
                | Type::Class { .. }
                | Type::Function(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. },
            ) => kinds.object = true,
        }
    }
}

/// The property a `delete` names.
#[derive(Clone, Copy)]
enum DeletedKey<'a, 'b> {
    /// `delete o[key]`.
    Computed(&'a Expression<'b>),
    /// `delete o.name`.
    Named(&'a oxc::ast::ast::IdentifierName<'b>),
}
