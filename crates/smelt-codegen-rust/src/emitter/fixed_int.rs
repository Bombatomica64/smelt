//! Emission of proven fixed-width integers ([`Type::FixedInt`]).
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631): a JavaScript `number`
//! that the compiler proved integral is kept "in a register as an integer". MIR
//! integer range analysis (`smelt_mir::opt::IntegerRange`) retypes such locals
//! and confines them to a few integer-closed forms, so this module only has to
//! render those forms:
//!
//! * `a + b`, `a - b` and the comparisons between `FixedInt` operands and
//!   integer constants, as plain Rust integer operators (the analysis proved
//!   the result stays in range, so no wrapping or checking is needed);
//! * `*`, `/`, `%`, the bit operators and shifts, where the analysis proved that
//!   Rust's operator gives JavaScript's result, or on `i32`s, where both wrap;
//! * the exact `ToFloat` conversion the analysis inserts wherever the value
//!   meets a `number` context (`i as f64`);
//! * a `FixedInt` list index, which needs no `f64` round trip.
//!
//! Bun's `int32` slots (`FixedInt(I32)`, from `import type { int32 } from
//! "bun"`) are storage only: the TypeScript frontend converts every read to a
//! `number` (`ToFloat`) and every proven store to the slot (`ToInt32`). An `i32`
//! takes part in an operation only in a temporary of the range analysis.

use smelt_hir::{BinOp, IntWidth};

use super::*;
use crate::rust::RustExpr;

/// How an operation between integers of a proven width is computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FixedIntRule {
    /// Between counters or indexes: by Rust's operator.
    Counters,
    /// Between `i32`s, by Rust's operator.
    Int32,
    /// Between `i32`s, by the method that wraps.
    WrappingInt32,
}

impl FunctionEmitter<'_> {
    /// The rule of `lhs op rhs` where at least one operand is an integer of a
    /// proven width; `None` for any other operation.
    ///
    /// The other operand is then of the same width or an integer constant
    /// (written without a suffix, so Rust infers the width). The range analysis
    /// only leaves an operator between integers where Rust's own gives
    /// JavaScript's result.
    pub(super) fn fixed_int_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<FixedIntRule>, EmitError> {
        let width = |operand: &Operand| -> Result<Option<IntWidth>, EmitError> {
            Ok(match self.mir.types.get(self.operand_ty(operand)?) {
                Some(Type::FixedInt(width)) => Some(*width),
                _ => None,
            })
        };
        let (left, right) = (width(lhs)?, width(rhs)?);
        if [left, right].contains(&Some(IntWidth::I32))
            && let Some(rule) = Self::int32_rule(op, rhs)
        {
            return Ok(Some(rule));
        }
        let is_counter =
            |held: Option<IntWidth>| matches!(held, Some(IntWidth::Usize | IntWidth::I64));
        let is_integer = |operand: &Operand, held| {
            is_counter(held) || matches!(operand, Operand::Const(Constant::Int(_)))
        };
        let has_rule = (is_counter(left) || is_counter(right))
            && is_integer(lhs, left)
            && is_integer(rhs, right)
            && !matches!(
                op,
                BinOp::JsLooseEq
                    | BinOp::JsLooseNotEq
                    | BinOp::And
                    | BinOp::Or
                    | BinOp::UShr
                    | BinOp::IMul
            );
        Ok(has_rule.then_some(FixedIntRule::Counters))
    }

    /// The rule of a bit operation between `i32`s, which wraps as JavaScript's
    /// does. Rust takes a constant count below 32 as it is; any other goes
    /// through the shifts that use its low five bits.
    fn int32_rule(op: BinOp, rhs: &Operand) -> Option<FixedIntRule> {
        let is_small_count = matches!(rhs, Operand::Const(Constant::Int(0..=31)));
        if matches!(op, BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor)
            || (matches!(op, BinOp::Shl | BinOp::Shr) && is_small_count)
        {
            Some(FixedIntRule::Int32)
        } else if matches!(op, BinOp::Shl | BinOp::Shr | BinOp::IMul) {
            Some(FixedIntRule::WrappingInt32)
        } else {
            None
        }
    }

    /// Writes `lhs op rhs` as `rule` says.
    pub(super) fn write_fixed_int_operation(
        &self,
        rule: FixedIntRule,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        // A method, and an operator that has to know its width, need a receiver
        // whose type is known.
        let left = match lhs {
            Operand::Const(Constant::Int(value)) if rule != FixedIntRule::Counters => {
                RustExpr::cast(format!("{value}_i32"))
            }
            Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => self.operand_expr(lhs)?,
        };
        let right = self.operand_expr(rhs)?;
        if rule != FixedIntRule::WrappingInt32 {
            return Ok(RustExpr::loose(format!(
                "{} {} {}",
                left.delimited(),
                smelt_hir::bin_op_text(op),
                right.delimited()
            )));
        }
        Ok(if op == BinOp::IMul {
            left.postfix(format!(".wrapping_mul({})", right.delimited()))
        } else {
            let method = if op == BinOp::Shl {
                "wrapping_shl"
            } else {
                "wrapping_shr"
            };
            left.postfix(format!(".{method}({} as u32)", right.as_cast_operand()))
        })
    }

    /// Renders a primitive conversion into or out of a `FixedInt`, if this is one.
    ///
    /// Every `FixedInt` value is exactly representable as an `f64`, so the
    /// `ToFloat`/`ToJsNumber` conversion is the plain `as f64` cast (mapped
    /// over an `Option` for an optional int32 slot). `ToInt32` stores a value
    /// the frontend proved to be a whole number in the `i32` range, so its
    /// `as i32` is exact as well. From another `FixedInt` it takes the low 32
    /// bits, or widens an `i32`.
    pub(super) fn fixed_int_cast_expr(
        &self,
        op: smelt_hir::PrimitiveCastOp,
        dest: &Type,
        operand: &Type,
        operand_expr: &RustExpr,
    ) -> Option<RustExpr> {
        let is_fixed = |ty: &TypeId| matches!(self.mir.types.get(*ty), Some(Type::FixedInt(_)));
        let is_float = |ty: &TypeId| matches!(self.mir.types.get(*ty), Some(Type::Float));
        match (op, dest, operand) {
            (
                smelt_hir::PrimitiveCastOp::ToFloat | smelt_hir::PrimitiveCastOp::ToJsNumber,
                Type::Float,
                Type::FixedInt(_),
            ) => Some(RustExpr::cast(format!(
                "{operand_expr} as f64",
                operand_expr = operand_expr.as_cast_operand()
            ))),
            (
                smelt_hir::PrimitiveCastOp::ToFloat,
                Type::Optional(to, _),
                Type::Optional(from, _),
            ) if is_float(to) && is_fixed(from) => Some(operand_expr.postfix(".map(f64::from)")),
            (
                smelt_hir::PrimitiveCastOp::ToInt32,
                Type::FixedInt(width),
                Type::Float | Type::FixedInt(_),
            ) => Some(RustExpr::cast(format!(
                "{operand_expr} as {}",
                width.rust_name(),
                operand_expr = operand_expr.as_cast_operand()
            ))),
            (
                smelt_hir::PrimitiveCastOp::ToInt32,
                Type::Optional(to, _),
                Type::Optional(from, _),
            ) if is_fixed(to) && is_float(from) => {
                Some(operand_expr.postfix(".map(|value| value as i32)"))
            }
            _ => None,
        }
    }

    /// The Rust cast suffix for a `.length` read stored in a `FixedInt` of `width`.
    ///
    /// A collection's `len()` is already a `usize`, so a `usize` destination
    /// needs no cast at all; `len_expr` is returned unchanged in that case
    /// unless it is a float literal (a function's declared arity).
    pub(super) fn fixed_int_len_expr(
        len_expr: String,
        is_float_literal: bool,
        width: smelt_hir::IntWidth,
    ) -> RustExpr {
        if width == smelt_hir::IntWidth::Usize && !is_float_literal {
            return RustExpr::from(len_expr);
        }
        RustExpr::cast(format!("{len_expr} as {}", width.rust_name()))
    }

    /// JavaScript `ToInt32` of a numeric expression, as an `i32` expression.
    ///
    /// Truncates toward zero, takes the result modulo `2^32` and reads it as a
    /// signed 32-bit integer; `NaN` and `±Infinity` are `0`. This is the exact
    /// spec algorithm (ECMA-262 `ToInt32`), so `x | 0`, `x as int32` and every
    /// int32 operator agree with every JavaScript engine.
    pub(super) fn js_to_int32_expr(value_text: &RustExpr) -> RustExpr {
        RustExpr::atom(format!(
            "{{ let smelt_int32_v = ({value_text} as f64).trunc(); if smelt_int32_v.is_finite() {{ smelt_int32_v.rem_euclid(4294967296.0) as u32 as i32 }} else {{ 0_i32 }} }}",
            value_text = value_text.as_cast_operand()
        ))
    }

    /// JavaScript `ToUint32` of a numeric expression, as a `u32` expression.
    pub(super) fn js_to_uint32_expr(value_text: &RustExpr) -> RustExpr {
        RustExpr::atom(format!(
            "{{ let smelt_uint32_v = ({value_text} as f64).trunc(); if smelt_uint32_v.is_finite() {{ smelt_uint32_v.rem_euclid(4294967296.0) as u32 }} else {{ 0_u32 }} }}",
            value_text = value_text.as_cast_operand()
        ))
    }

    /// JavaScript `a << b`, `a >> b` and `Math.imul(a, b)` on `number`s.
    ///
    /// All three take `ToInt32(a)`; the shifts take the count as
    /// `ToUint32(b) & 31`, `<<` wraps out of the int32 range, `>>` is the
    /// arithmetic (sign-propagating) shift, and `Math.imul` is the low 32 bits
    /// of the product read as signed. The int32 result converts to `f64`
    /// exactly (or to `i64` for an `Int` destination).
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "sub-dispatch: the only caller passes `Shl`, `Shr` or `IMul`, so the catch-all is `Shr`"
    )]
    pub(super) fn js_int32_binary_expr(
        op: smelt_hir::BinOp,
        lhs_text: &RustExpr,
        rhs_text: &RustExpr,
        result_cast: &str,
    ) -> RustExpr {
        let lhs = Self::js_to_int32_expr(lhs_text);
        let int32 = match op {
            smelt_hir::BinOp::IMul => format!(
                "({lhs}).wrapping_mul({})",
                Self::js_to_int32_expr(rhs_text).delimited(),
                lhs = lhs.delimited()
            ),
            smelt_hir::BinOp::Shl => {
                format!(
                    "({lhs}).wrapping_shl({} & 31)",
                    Self::js_to_uint32_expr(rhs_text).as_binary_operand(),
                    lhs = lhs.delimited()
                )
            }
            _ => format!(
                "({lhs}).wrapping_shr({} & 31)",
                Self::js_to_uint32_expr(rhs_text).as_binary_operand(),
                lhs = lhs.delimited()
            ),
        };
        RustExpr::atom(format!("(({int32}) as {result_cast})"))
    }

    /// A `FixedInt` element index rendered as a Rust `usize`, if `index` is one.
    ///
    /// A `usize` index is used as is. A signed one goes through the same
    /// "negative addresses nothing" conversion as any other index, but straight
    /// from the integer, without the `f64` round trip.
    pub(super) fn fixed_int_index_expr(
        &self,
        index: &Operand,
        usize_conversion: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        match self.mir.types.get(self.operand_ty(index)?) {
            Some(Type::FixedInt(smelt_hir::IntWidth::Usize)) => Ok(Some(self.operand_expr(index)?)),
            // `usize::try_from` accepts any signed width directly, so the
            // integer is bound as it is.
            Some(Type::FixedInt(_)) => Ok(Some(RustExpr::atom(format!(
                "{{ let smelt_normalized = {}; {usize_conversion} }}",
                self.operand_expr(index)?.delimited()
            )))),
            _ => Ok(None),
        }
    }
}
