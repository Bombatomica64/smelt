//! `Number.isInteger(x)` and its kind, and the coercing `isNaN` and `isFinite`.
//!
//! The `Number.*` tests coerce nothing: they answer `false` for every value that
//! is no number, so `'5'` is not an integer though `Number('5')` is. The coercing
//! globals reach here with a value the frontend made a number first.

use smelt_hir::{NumericPredicateOp, Type, TypeId};
use smelt_mir::{Constant, Operand};

use super::super::FunctionEmitter;
use crate::EmitError;
use crate::rust::RustExpr;

/// Which part of a value is the number that is tested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum NumberTest {
    /// All of it.
    Itself,
    /// A literal, which has no type of its own to call a method on.
    Literal,
    /// The present value of an optional; an absent one is no number.
    Present {
        /// Whether `null` and `undefined` are two layers of it.
        is_nested: bool,
    },
    /// These arms of a union.
    Arms {
        /// The union.
        union: TypeId,
        /// The arms that are numbers.
        numbers: Vec<usize>,
    },
    /// What the tag of an erased value says is one.
    Tag,
    /// None: no value of the type is a number.
    Never,
}

/// The test of the number bound as `smelt_value`.
const fn bound_test(op: NumericPredicateOp) -> &'static str {
    match op {
        NumericPredicateOp::IsFinite => "smelt_value.is_finite()",
        // The fraction of an infinity is `NaN`.
        NumericPredicateOp::IsInteger => "smelt_value.fract() == 0.0",
        NumericPredicateOp::IsNaN => "smelt_value.is_nan()",
        NumericPredicateOp::IsSafeInteger => {
            "smelt_value.fract() == 0.0 && smelt_value.abs() <= 9007199254740991.0"
        }
    }
}

impl FunctionEmitter<'_> {
    /// Where the number in `operand` is.
    ///
    /// # Errors
    /// When the operand has no type.
    pub(in crate::emitter) fn number_test(
        &self,
        operand: &Operand,
    ) -> Result<NumberTest, EmitError> {
        let ty = self.operand_ty(operand)?;
        if self.is_numeric_type(ty) {
            return Ok(
                if matches!(
                    operand,
                    Operand::Const(Constant::Float(_) | Constant::Int(_))
                ) {
                    NumberTest::Literal
                } else {
                    NumberTest::Itself
                },
            );
        }
        let (payload, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        if (undefined || null) && self.is_numeric_type(payload) {
            return Ok(NumberTest::Present {
                is_nested: undefined && null,
            });
        }
        if let Some(members) = self.concrete_union_members(ty) {
            let numbers: Vec<_> = members
                .iter()
                .enumerate()
                .filter(|(_, member)| self.is_numeric_type(**member))
                .map(|(index, _)| index)
                .collect();
            return Ok(if numbers.is_empty() {
                NumberTest::Never
            } else {
                NumberTest::Arms { union: ty, numbers }
            });
        }
        let held = match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => ty,
        };
        Ok(
            if self.has_dynamic_shape(held) || self.lifted_param_copy(operand)?.is_some() {
                NumberTest::Tag
            } else {
                NumberTest::Never
            },
        )
    }

    /// Whether the number in `operand` passes `op`.
    ///
    /// # Errors
    /// When the operand cannot be written.
    pub(in crate::emitter) fn numeric_predicate_expr(
        &self,
        op: NumericPredicateOp,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let rule = self.number_test(operand)?;
        let test = bound_test(op);
        Ok(match rule {
            NumberTest::Never => RustExpr::path("false"),
            NumberTest::Present { is_nested } => {
                let mut value = self.operand_expr(operand)?;
                if is_nested {
                    value = value.cloned_value().postfix(".flatten()");
                }
                value.postfix(format!(
                    ".map_or(false, |smelt_value| {{ let smelt_value = smelt_value as f64; {test} }})"
                ))
            }
            NumberTest::Arms { union, numbers } => {
                let name = self.union_name(union);
                let arms: Vec<_> = numbers
                    .iter()
                    .map(|index| format!("{name}::M{index}(smelt_value)"))
                    .collect();
                RustExpr::atom(format!(
                    "(match &{} {{ {} => {{ let smelt_value = *smelt_value as f64; {test} }}, _ => false }})",
                    self.operand_expr(operand)?.tight(),
                    arms.join(" | ")
                ))
            }
            // Genuine dynamic boundary: the static type of the value is erased
            // (a source `unknown`, a type parameter), and the answer is what
            // its tag says.
            NumberTest::Tag => RustExpr::chain(format!(
                "smelt_erased_number_is({}, |smelt_value| {test})",
                self.value_at_type(operand, self.type_id(Type::Unknown)?)?
                    .looked_at()
                    .delimited()
            )),
            NumberTest::Itself | NumberTest::Literal => {
                let value = self.float_operand_expr(operand)?;
                let method = |name: &str| {
                    if rule == NumberTest::Literal {
                        RustExpr::chain(format!("f64::{name}({})", value.delimited()))
                    } else {
                        value.postfix(format!(".{name}()"))
                    }
                };
                match op {
                    NumericPredicateOp::IsFinite => method("is_finite"),
                    NumericPredicateOp::IsNaN => method("is_nan"),
                    NumericPredicateOp::IsInteger => {
                        RustExpr::loose(format!("{} == 0.0", method("fract").tight()))
                    }
                    // Bound once: both halves of the test read it.
                    NumericPredicateOp::IsSafeInteger => RustExpr::atom(format!(
                        "{{ let smelt_value: f64 = {}; {test} }}",
                        value.delimited()
                    )),
                }
            }
        })
    }
}
