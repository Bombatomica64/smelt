//! Bitwise operators and shifts.
//!
//! JavaScript converts both operands to 32 bits, whatever number they are, and
//! answers a signed 32-bit number; `>>>` answers an unsigned one. Python's
//! operators work on whole integers, and on two `bool`s answer a `bool`.

use smelt_hir::{BinOp, Type, TypeId};
use smelt_mir::Operand;

use super::super::{AbsentSpelling, FunctionEmitter};
use super::arithmetic::Reading;
use crate::EmitError;
use crate::rust::RustExpr;

/// How a bitwise operator or a shift is computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum BitsRule {
    /// `>>>`: 32 bits without a sign.
    Unsigned,
    /// A shift or a product of two signed 32-bit numbers.
    Int32,
    /// A shift of a whole integer.
    Wide,
    /// `&`, `|` or `^` of two `bool`s.
    Booleans,
    /// `&`, `|` or `^` of two signed 32-bit numbers.
    Bitwise,
}

impl FunctionEmitter<'_> {
    /// The rule of the bitwise operator or shift `op`; `None` for any other.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only the bitwise operators and shifts work on bits"
    )]
    pub(super) fn bits_rule(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
        dest_ty: TypeId,
    ) -> Option<BitsRule> {
        // A shift of an `Int` in JavaScript is a `bigint`'s, not 32 bits wide.
        let is_int = |ty| matches!(self.mir.types.get(ty), Some(Type::Int));
        let is_int32 =
            self.absent_spelling() == AbsentSpelling::Undefined && !is_int(left) && !is_int(right);
        match op {
            BinOp::UShr => Some(BitsRule::Unsigned),
            BinOp::Shl | BinOp::Shr | BinOp::IMul if is_int32 => Some(BitsRule::Int32),
            BinOp::Shl | BinOp::Shr => Some(BitsRule::Wide),
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                Some(if self.mir.types.get(dest_ty) == Some(&Type::Bool) {
                    BitsRule::Booleans
                } else {
                    BitsRule::Bitwise
                })
            }
            _ => None,
        }
    }

    /// Writes `lhs op rhs` as `rule` says.
    pub(super) fn write_bits(
        &self,
        rule: BitsRule,
        op: BinOp,
        (lhs, rhs): (&Operand, &Operand),
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let sign = smelt_hir::bin_op_text(op);
        if rule == BitsRule::Booleans {
            return Ok(RustExpr::loose(format!(
                "{} {sign} {}",
                self.operand_expr(lhs)?.as_binary_operand(),
                self.operand_expr(rhs)?.as_binary_operand()
            )));
        }
        let (left, right) = (self.bits_operand(lhs)?, self.bits_operand(rhs)?);
        let answer = self.bits_answer_type(dest_ty);
        if rule == BitsRule::Int32 {
            return Ok(Self::js_int32_binary_expr(op, &left, &right, answer));
        }
        let left_whole = self.numeric_trunc_f64_expr(&left);
        let right_whole = self.numeric_trunc_f64_expr(&right);
        if rule == BitsRule::Wide {
            return Ok(RustExpr::loose(format!(
                "(({} as i128) {sign} (({} as u32).min(127))) as {answer}",
                left_whole.as_cast_operand(),
                right_whole.as_cast_operand()
            )));
        }
        let (one, other) = (left_whole.delimited(), right_whole.delimited());
        Ok(RustExpr::atom(if rule == BitsRule::Unsigned {
            format!(
                "{{ let smelt_shift_value = {one}; let smelt_shift_value = if smelt_shift_value.is_finite() {{ smelt_shift_value.rem_euclid(4294967296.0) as u32 }} else {{ 0_u32 }}; let smelt_shift_count = {other}; let smelt_shift_count = if smelt_shift_count.is_finite() {{ smelt_shift_count.rem_euclid(4294967296.0) as u32 }} else {{ 0_u32 }}; (smelt_shift_value >> (smelt_shift_count & 31)) as {answer} }}"
            )
        } else {
            format!(
                "({{ let smelt_bit_lhs = {{ let smelt_bit_v = {one}; if smelt_bit_v.is_finite() {{ smelt_bit_v.trunc().rem_euclid(4294967296.0) as u32 as i32 }} else {{ 0_i32 }} }}; let smelt_bit_rhs = {{ let smelt_bit_v = {other}; if smelt_bit_v.is_finite() {{ smelt_bit_v.trunc().rem_euclid(4294967296.0) as u32 as i32 }} else {{ 0_i32 }} }}; (smelt_bit_lhs {sign} smelt_bit_rhs) as {answer} }})"
            )
        }))
    }

    /// The Rust type a 32-bit result is cast to for a destination of type `dest_ty`.
    fn bits_answer_type(&self, dest_ty: TypeId) -> &'static str {
        match self.mir.types.get(dest_ty) {
            Some(Type::Int) => "i64",
            // The range analysis proved that this type holds the result.
            Some(Type::FixedInt(width)) => width.rust_name(),
            _ => "f64",
        }
    }

    /// An operand of a bitwise or shift operator, as a number: a machine number
    /// is one, and any other value is converted by `ToNumber`.
    fn bits_operand(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        if self.is_numeric_type(ty) {
            return self.write_reading(Reading::Own, operand);
        }
        Ok(RustExpr::atom(format!(
            "({})",
            self.write_reading(self.number_reading(ty)?, operand)?
                .delimited()
        )))
    }
}
