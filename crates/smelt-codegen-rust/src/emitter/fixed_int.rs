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

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Renders an integer-closed binary operation over `FixedInt` operands.
    ///
    /// Returns `None` unless at least one operand is a `FixedInt`; the other is
    /// then a `FixedInt` of the same width or an integer constant (rendered
    /// unsuffixed, so Rust infers the width). The range analysis only leaves an
    /// operator between integers where Rust's own gives JavaScript's result.
    pub(super) fn fixed_int_binary_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if let Some(wrapped) = self.wrapping_int32_expr(op, lhs, rhs)? {
            return Ok(Some(wrapped));
        }
        let counter = |ty: TypeId| {
            matches!(
                self.mir.types.get(ty),
                Some(Type::FixedInt(
                    smelt_hir::IntWidth::Usize | smelt_hir::IntWidth::I64
                ))
            )
        };
        let lhs_fixed = counter(self.operand_ty(lhs)?);
        let rhs_fixed = counter(self.operand_ty(rhs)?);
        if !lhs_fixed && !rhs_fixed {
            return Ok(None);
        }
        let integer_side = |operand: &Operand, fixed: bool| {
            fixed || matches!(operand, Operand::Const(Constant::Int(_)))
        };
        if !integer_side(lhs, lhs_fixed) || !integer_side(rhs, rhs_fixed) {
            return Ok(None);
        }
        if !matches!(
            op,
            smelt_hir::BinOp::Add
                | smelt_hir::BinOp::Sub
                | smelt_hir::BinOp::Mul
                | smelt_hir::BinOp::Div
                | smelt_hir::BinOp::Rem
                | smelt_hir::BinOp::BitAnd
                | smelt_hir::BinOp::BitOr
                | smelt_hir::BinOp::BitXor
                | smelt_hir::BinOp::Shl
                | smelt_hir::BinOp::Shr
                | smelt_hir::BinOp::Lt
                | smelt_hir::BinOp::Lte
                | smelt_hir::BinOp::Gt
                | smelt_hir::BinOp::Gte
                | smelt_hir::BinOp::Eq
                | smelt_hir::BinOp::NotEq
                | smelt_hir::BinOp::StrictEq
                | smelt_hir::BinOp::StrictNotEq
                | smelt_hir::BinOp::JsStrictEq
                | smelt_hir::BinOp::JsStrictNotEq
        ) {
            return Ok(None);
        }
        Ok(Some(RustExpr::loose(format!(
            "{} {} {}",
            self.operand_expr(lhs)?.delimited(),
            smelt_hir::bin_op_text(op),
            self.operand_expr(rhs)?.delimited()
        ))))
    }

    /// Renders a bit operation between `i32`s, which wraps as JavaScript's does.
    ///
    /// Rust takes a constant count below 32 as it is; any other goes through the
    /// shifts that use its low five bits.
    fn wrapping_int32_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let is_int32 = |operand: &Operand| -> Result<bool, EmitError> {
            Ok(matches!(
                self.mir.types.get(self.operand_ty(operand)?),
                Some(Type::FixedInt(smelt_hir::IntWidth::I32))
            ))
        };
        if !is_int32(lhs)? && !is_int32(rhs)? {
            return Ok(None);
        }
        let is_plain = matches!(
            op,
            smelt_hir::BinOp::BitAnd | smelt_hir::BinOp::BitOr | smelt_hir::BinOp::BitXor
        ) || (matches!(op, smelt_hir::BinOp::Shl | smelt_hir::BinOp::Shr)
            && matches!(rhs, Operand::Const(Constant::Int(0..=31))));
        let method = if is_plain {
            None
        } else if op == smelt_hir::BinOp::Shl {
            Some("wrapping_shl")
        } else if op == smelt_hir::BinOp::Shr {
            Some("wrapping_shr")
        } else if op == smelt_hir::BinOp::IMul {
            Some("wrapping_mul")
        } else {
            return Ok(None);
        };
        // A method needs a receiver whose type is known.
        let receiver = if let Operand::Const(Constant::Int(value)) = lhs {
            RustExpr::cast(format!("{value}_i32"))
        } else {
            self.operand_expr(lhs)?
        };
        let argument = self.operand_expr(rhs)?;
        Ok(Some(match method {
            None => RustExpr::loose(format!(
                "{} {} {}",
                receiver.delimited(),
                smelt_hir::bin_op_text(op),
                argument.delimited()
            )),
            Some("wrapping_mul") => {
                receiver.postfix(format!(".wrapping_mul({})", argument.delimited()))
            }
            Some(shift) => {
                receiver.postfix(format!(".{shift}({} as u32)", argument.as_cast_operand()))
            }
        }))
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
