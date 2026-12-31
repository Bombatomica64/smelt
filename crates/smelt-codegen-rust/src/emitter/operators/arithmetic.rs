//! Arithmetic, comparisons of order and logic: one Rust operator between two
//! operands, each read at the type the operator needs.

use smelt_hir::{BinOp, Language, Type, TypeId};
use smelt_mir::Operand;

use super::super::FunctionEmitter;
use super::Operation;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// How an operand is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Reading {
    /// As it is.
    Own,
    /// As a value of this type.
    At(TypeId),
    /// The machine number it holds, as this one: beside a comparison sign, so a
    /// conversion is delimited (`x as f64 < y` opens a list of type arguments).
    Number(TypeId),
    /// JavaScript's `ToNumber` of it ([`super::cast::NumberOf`]).
    ToNumber,
    /// The present number at `target`, `0` for an absent one.
    OrZero {
        /// The type of the present value.
        held: TypeId,
        /// The type it is read at.
        target: TypeId,
    },
    /// Whether it is truthy.
    Truth,
}

/// What becomes of the number an operator gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Answer {
    /// It is the answer.
    Value,
    /// Its whole part, as an `i64`.
    Truncated,
    /// Its text, as a string of this language: JavaScript's or Python's.
    Text {
        /// Whether it is JavaScript's.
        is_js: bool,
    },
    /// The erased number.
    Erased,
}

/// Rust's own operator between two operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) struct Infix {
    /// How the left operand is read.
    pub(in crate::emitter) left: Reading,
    /// How the right operand is read.
    pub(in crate::emitter) right: Reading,
    /// Whether each operand is written in parentheses: a conversion in it may
    /// end in a cast, and `x as f64 < y` does not parse.
    pub(in crate::emitter) is_grouped: bool,
    /// What becomes of the result.
    pub(in crate::emitter) answer: Answer,
}

impl Infix {
    /// The operator on the operands as they are.
    pub(super) const OWN: Self = Self::of(Reading::Own, Reading::Own);

    /// The operator on operands read this way.
    const fn of(left: Reading, right: Reading) -> Self {
        Self {
            left,
            right,
            is_grouped: false,
            answer: Answer::Value,
        }
    }

    /// [`Self::of`], each operand in parentheses.
    const fn grouped(left: Reading, right: Reading) -> Self {
        Self {
            left,
            right,
            is_grouped: true,
            answer: Answer::Value,
        }
    }
}

/// Whether `op` is `+`, `-`, `*`, `/` or `%`.
const fn is_arithmetic(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
    )
}

impl FunctionEmitter<'_> {
    /// How an operand of type `ty` is read by an operator that takes its number.
    ///
    /// JavaScript converts what is no number: `null` is `0`, `undefined` is
    /// `NaN`, and a string, a list or an erased value is what `Number` makes of
    /// it.
    pub(super) fn number_reading(&self, ty: TypeId) -> Result<Reading, EmitError> {
        let is_converted = self.has_dynamic_shape(ty)
            || self.is_text_type(ty)
            || self.optional_inner_ty(ty).is_some();
        if self.indexes_utf16() && is_converted {
            return Ok(Reading::ToNumber);
        }
        let float = self.type_id(Type::Float)?;
        Ok(match self.optional_inner_ty(ty) {
            Some(held) if self.is_numeric_type(held) => Reading::OrZero {
                held,
                target: float,
            },
            _ => Reading::At(float),
        })
    }

    /// An operator other than an equality with an operand that may be absent;
    /// `None` when neither may, or no rule here takes the pair.
    pub(super) fn optional_operands_infix(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
        dest_ty: TypeId,
    ) -> Result<Option<Infix>, EmitError> {
        let (left_held, right_held) = (self.optional_inner_ty(left), self.optional_inner_ty(right));
        if left_held.is_none() && right_held.is_none() {
            return Ok(None);
        }
        // Beside an erased value both sides become numbers, an absent one `NaN`,
        // and no order holds of a `NaN`. Text compares as text, by another rule.
        let is_text = |ty, held: Option<TypeId>| {
            self.is_text_type(ty) || held.is_some_and(|inner| self.is_text_type(inner))
        };
        let is_erased = |ty, held: Option<TypeId>| self.has_dynamic_shape(held.unwrap_or(ty));
        let (is_left_erased, is_right_erased) =
            (is_erased(left, left_held), is_erased(right, right_held));
        if op.is_ordering() && self.orders_by_value(is_left_erased, is_right_erased) {
            return Ok(None);
        }
        if op.is_ordering()
            && (is_left_erased || is_right_erased)
            && !is_text(left, left_held)
            && !is_text(right, right_held)
        {
            return Ok(Some(Infix::grouped(
                self.number_reading(left)?,
                self.number_reading(right)?,
            )));
        }
        // A number beside one that may be absent.
        if left_held.is_some() == right_held.is_some() {
            return Ok(None);
        }
        let (left_number, right_number) = (left_held.unwrap_or(left), right_held.unwrap_or(right));
        if !self.is_numeric_type(left_number) || !self.is_numeric_type(right_number) {
            return Ok(None);
        }
        let target = self.common_numeric_type(left_number, right_number, dest_ty)?;
        let read = |held: Option<TypeId>| {
            held.map_or(Reading::At(target), |inner| Reading::OrZero {
                held: inner,
                target,
            })
        };
        Ok(Some(Infix::of(read(left_held), read(right_held))))
    }

    /// Arithmetic with an erased operand, or with a string where the operator is
    /// not `+`: both operands become numbers.
    pub(super) fn erased_arithmetic_infix(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
        dest_ty: TypeId,
    ) -> Result<Option<Infix>, EmitError> {
        let is_text = op != BinOp::Add && (self.is_text_type(left) || self.is_text_type(right));
        if !is_arithmetic(op)
            || !(self.has_dynamic_shape(left) || self.has_dynamic_shape(right) || is_text)
        {
            return Ok(None);
        }
        let answer = match self.mir.types.get(dest_ty) {
            Some(Type::Int) => Answer::Truncated,
            Some(Type::Float) => Answer::Value,
            Some(Type::String) => Answer::Text { is_js: true },
            Some(Type::PyStr) => Answer::Text { is_js: false },
            _ => Answer::Erased,
        };
        Ok(Some(Infix {
            answer,
            ..Infix::of(self.number_reading(left)?, self.number_reading(right)?)
        }))
    }

    /// Whether the runtime orders the values, by which operands are erased: two
    /// erased ones may both be texts, and one may be a `bigint`, which has an order
    /// beside a number and no conversion to one.
    fn orders_by_value(&self, is_left_erased: bool, is_right_erased: bool) -> bool {
        (is_left_erased && is_right_erased)
            || (self.context.needs_bigint() && (is_left_erased || is_right_erased))
    }

    /// An order between a string and a number, or with an erased value.
    ///
    /// JavaScript compares two strings by their text and any other pair as
    /// numbers. So a string beside a number is read as one, and two values of
    /// which each may be a string are left to the runtime. A `bigint` is never
    /// rounded to an `f64`, so it is compared by the runtime too.
    pub(super) fn ordering_operation(
        &self,
        left: TypeId,
        right: TypeId,
    ) -> Result<Option<Operation>, EmitError> {
        let types = &self.mir.types;
        let float = self.type_id(Type::Float)?;
        let (is_left_text, is_right_text) = (self.is_text_type(left), self.is_text_type(right));
        if is_left_text != is_right_text {
            let beside = if is_left_text { right } else { left };
            if self.is_numeric_type(beside) {
                let read = |is_text| {
                    if is_text {
                        Reading::ToNumber
                    } else {
                        Reading::At(float)
                    }
                };
                return Ok(Some(Operation::Infix(Infix::grouped(
                    read(is_left_text),
                    read(is_right_text),
                ))));
            }
        }
        let is_js_text = |ty| types.get(ty) == Some(&Type::String);
        let holds_erased = |ty| self.has_dynamic_shape(self.optional_inner_ty(ty).unwrap_or(ty));
        if (is_js_text(left) && holds_erased(right))
            || (is_js_text(right) && holds_erased(left))
            || self.orders_by_value(holds_erased(left), holds_erased(right))
        {
            return Ok(Some(Operation::ErasedOrdering));
        }
        let may_be_absent = |ty| self.optional_inner_ty(ty).is_some();
        let (is_left_erased, is_right_erased) =
            (self.has_dynamic_shape(left), self.has_dynamic_shape(right));
        if may_be_absent(left)
            || may_be_absent(right)
            || is_left_text
            || is_right_text
            || (!is_left_erased && !is_right_erased)
        {
            return Ok(None);
        }
        let (is_left_big, is_right_big) = (self.is_bigint_type(left), self.is_bigint_type(right));
        if !(is_left_erased || is_left_big || self.is_numeric_type(left))
            || !(is_right_erased || is_right_big || self.is_numeric_type(right))
        {
            return Ok(None);
        }
        if is_left_big || is_right_big {
            return Ok(Some(Operation::ErasedOrdering));
        }
        Ok(Some(Operation::Infix(Infix::grouped(
            self.number_reading(left)?,
            self.number_reading(right)?,
        ))))
    }

    /// A comparison of two machine numbers, at the one type Rust compares them.
    pub(super) fn numeric_comparison_infix(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
        dest_ty: TypeId,
    ) -> Result<Option<Infix>, EmitError> {
        let is_comparison = op.is_ordering()
            || matches!(
                op,
                BinOp::Eq | BinOp::NotEq | BinOp::JsStrictEq | BinOp::JsStrictNotEq
            );
        if !is_comparison || !self.is_numeric_type(left) || !self.is_numeric_type(right) {
            return Ok(None);
        }
        let target = Reading::Number(self.common_numeric_type(left, right, dest_ty)?);
        Ok(Some(Infix::of(target, target)))
    }

    /// Arithmetic that answers a machine number, and logic that answers a `bool`.
    pub(super) fn typed_infix(&self, op: BinOp, dest_ty: TypeId) -> Option<Infix> {
        if is_arithmetic(op) && self.is_numeric_type(dest_ty) {
            let target = Reading::At(dest_ty);
            return Some(Infix::of(target, target));
        }
        let is_logic = matches!(op, BinOp::And | BinOp::Or)
            && matches!(self.mir.types.get(dest_ty), Some(Type::Bool));
        is_logic.then_some(Infix::of(Reading::Truth, Reading::Truth))
    }

    /// The machine number two operands are computed as.
    fn common_numeric_type(
        &self,
        left: TypeId,
        right: TypeId,
        dest_ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        if self.is_numeric_type(dest_ty) {
            return Ok(dest_ty);
        }
        let is_float = |ty| matches!(self.mir.types.get(ty), Some(Type::Float));
        self.type_id(if is_float(left) || is_float(right) {
            Type::Float
        } else {
            Type::Int
        })
    }

    /// `operand`, read as `reading` says.
    pub(super) fn write_reading(
        &self,
        reading: Reading,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        match reading {
            Reading::Own => self.operand_expr(operand),
            Reading::At(ty) => self.value_at_type(operand, ty),
            Reading::Number(ty) => self.rendered_at_type(
                &self.operand_expr(operand)?,
                self.operand_ty(operand)?,
                ty,
                &self.render_scope(),
            ),
            Reading::ToNumber => self.to_number(operand),
            Reading::OrZero { held, target } => {
                let value = self.operand_expr(operand)?;
                let present = match self.mir.types.get(held) {
                    Some(Type::Int) => value.postfix(".unwrap_or(0_i64)"),
                    Some(Type::Float) => value.postfix(".unwrap_or(0.0)"),
                    _ => value,
                };
                self.rendered_at_type(&present, held, target, &self.render_scope())
            }
            Reading::Truth => self.truthy_operand_expr(operand),
        }
    }

    /// Writes one side of `op`: a comparison only looks at a value it reads as
    /// it is, any other operator takes it.
    fn write_infix_side(
        &self,
        op: BinOp,
        reading: Reading,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let is_comparison = matches!(
            op,
            BinOp::Lt
                | BinOp::Lte
                | BinOp::Gt
                | BinOp::Gte
                | BinOp::Eq
                | BinOp::NotEq
                | BinOp::StrictEq
                | BinOp::StrictNotEq
                | BinOp::JsStrictEq
                | BinOp::JsStrictNotEq
        );
        if is_comparison && reading == Reading::Own {
            self.operand_value_place_expr(operand)
        } else {
            self.write_reading(reading, operand)
        }
    }

    /// Whether `op` is the remainder of two JavaScript numbers held as `f64`, for
    /// which Rust's `%` calls `fmod`: the runtime has a faster one. Integers have
    /// an operator of their own (`Operation::FixedInt`).
    fn is_float_remainder(
        &self,
        infix: Infix,
        op: BinOp,
        lhs: &Operand,
    ) -> Result<bool, EmitError> {
        if op != BinOp::Rem || self.function.language != Language::TypeScript {
            return Ok(false);
        }
        let read_as = match infix.left {
            Reading::At(ty) | Reading::Number(ty) | Reading::OrZero { target: ty, .. } => ty,
            Reading::Own => self.operand_ty(lhs)?,
            Reading::ToNumber => return Ok(true),
            Reading::Truth => return Ok(false),
        };
        Ok(matches!(self.mir.types.get(read_as), Some(Type::Float)))
    }

    /// Writes `lhs op rhs` as `infix` says.
    pub(super) fn write_infix(
        &self,
        infix: Infix,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let left = self.write_infix_side(op, infix.left, lhs)?;
        let right = self.write_infix_side(op, infix.right, rhs)?;
        let sign = smelt_hir::bin_op_text(op);
        let result = if self.is_float_remainder(infix, op, lhs)? {
            self.context.note_emitted_need(Need::NumberRemainder);
            RustExpr::chain(format!(
                "{}({}, {})",
                smelt_stdlib::runtime_symbols::math::REMAINDER,
                left.delimited(),
                right.delimited()
            ))
        } else if infix.is_grouped {
            RustExpr::loose(format!(
                "({}) {sign} ({})",
                left.delimited(),
                right.delimited()
            ))
        } else {
            RustExpr::loose(format!("{} {sign} {}", left.delimited(), right.delimited()))
        };
        Ok(match infix.answer {
            Answer::Value => result,
            Answer::Truncated => RustExpr::loose(format!(
                "({} as f64).trunc() as i64",
                result.parenthesized_if_needed()
            )),
            Answer::Text { is_js: true } => RustExpr::chain(format!(
                "JsString::from({}.to_string())",
                result.parenthesized_if_needed()
            )),
            Answer::Text { is_js: false } => result.postfix(".to_string()"),
            Answer::Erased => self.erase_f64_expr(&result)?,
        })
    }

    /// The order `op` asks of two erased values, by the runtime's comparison.
    pub(super) fn write_erased_ordering(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let left = self.converted_operand_expr(lhs)?;
        let right = self.converted_operand_expr(rhs)?;
        let strict = if matches!(op, BinOp::Lt | BinOp::Lte) {
            "::std::cmp::Ordering::Less"
        } else {
            "::std::cmp::Ordering::Greater"
        };
        let or_equal = if matches!(op, BinOp::Lte | BinOp::Gte) {
            " | ::std::cmp::Ordering::Equal"
        } else {
            ""
        };
        Ok(RustExpr::atom(format!(
            "matches!(smelt_unknown_js_relational_ordering({}, {}), Some({strict}{or_equal}))",
            left.looked_at().delimited(),
            right.looked_at().delimited()
        )))
    }
}
