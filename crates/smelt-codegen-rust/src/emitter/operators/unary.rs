//! `!` and unary `-`.

use smelt_hir::{PrimitiveCastOp, Type, TypeId, UnaryOp};
use smelt_mir::Operand;

use super::super::FunctionEmitter;
use crate::EmitError;
use crate::rust::RustExpr;

/// How a unary operator is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum UnaryRule {
    /// `!`: the value is not truthy.
    Not,
    /// `-` of a Python `int`.
    PyInt,
    /// `-` of a `bigint`.
    BigInt {
        /// Whether the result is erased.
        is_erased: bool,
    },
    /// `-` of a number.
    Number {
        /// The conversion that makes the operand one.
        conversion: Option<PrimitiveCastOp>,
        /// Whether the result is erased.
        is_erased: bool,
    },
}

impl FunctionEmitter<'_> {
    /// How `op` is applied to a value of type `ty`, for a destination of type
    /// `dest_ty`.
    pub(in crate::emitter) fn unary_rule(
        &self,
        op: UnaryOp,
        ty: TypeId,
        dest_ty: TypeId,
    ) -> UnaryRule {
        if op == UnaryOp::Not {
            return UnaryRule::Not;
        }
        if self.is_py_int_type(ty) {
            return UnaryRule::PyInt;
        }
        let is_erased = self.mir.types.get(dest_ty) == Some(&Type::Unknown);
        if self.is_bigint_type(ty) {
            return UnaryRule::BigInt { is_erased };
        }
        let is_dynamic = matches!(
            self.mir.types.get(ty),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never)
        );
        UnaryRule::Number {
            conversion: is_dynamic.then(|| {
                if self.may_convert_itself(ty) {
                    PrimitiveCastOp::ToJsNumber
                } else {
                    PrimitiveCastOp::ToFloat
                }
            }),
            is_erased,
        }
    }

    /// `op operand`, for a destination of type `dest_ty`.
    ///
    /// # Errors
    /// An operand that has no Rust form.
    pub(in crate::emitter) fn unary_expr(
        &self,
        op: UnaryOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match self.unary_rule(op, self.operand_ty(operand)?, dest_ty) {
            UnaryRule::Not => Ok(RustExpr::loose(format!(
                "!({})",
                self.truthy_operand_expr(operand)?.delimited()
            ))),
            UnaryRule::PyInt => Ok(RustExpr::loose(format!(
                "-{}",
                self.py_int_ref_expr(operand)?.tight()
            ))),
            UnaryRule::BigInt { is_erased } => {
                let negated =
                    RustExpr::loose(format!("-{}", self.bigint_ref_expr(operand)?.tight()));
                if is_erased {
                    self.erase_rendered(&negated, self.type_id(Type::BigInt)?)
                } else {
                    Ok(negated)
                }
            }
            UnaryRule::Number {
                conversion,
                is_erased,
            } => {
                let float = self.type_id(Type::Float)?;
                let number = match conversion {
                    Some(cast) => self.primitive_cast_expr(cast, operand, float)?,
                    None => self.operand_expr(operand)?,
                };
                if is_erased {
                    self.erase_rendered(
                        &RustExpr::cast(format!("-({})", number.delimited())),
                        float,
                    )
                } else {
                    Ok(RustExpr::loose(format!("-{}", number.tight())))
                }
            }
        }
    }
}
