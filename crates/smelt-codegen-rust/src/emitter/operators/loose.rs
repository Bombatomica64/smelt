//! JavaScript's `==` across kinds of values (`"1" == 1`, `null == undefined`).
//!
//! Where every value of both operands is a number, a `bigint`, a string, a
//! `bool` or a symbol, each pair of kinds has its own typed comparison
//! ([`crate::loose_equality`]). The scan for the erased runtime asks the same
//! classifier, so a comparison decided here never needs it.

use smelt_hir::TypeId;
use smelt_mir::Operand;

use super::super::FunctionEmitter;
use crate::EmitError;
use crate::loose_equality::{LooseKind, arm_value, constant_kind, operand_kinds, pair_equality};
use crate::rust::RustExpr;

/// How `==` compares two values that may be of different kinds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum LooseRule {
    /// Two values, each of one kind.
    Kinds(LooseKind, LooseKind),
    /// Each arm of one side with each arm of the other.
    Arms(LooseSide, LooseSide),
    /// The erased values, by the runtime's rule.
    Erased,
}

/// The kinds one side can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) struct LooseSide {
    /// The kinds, in the order of the arms of its union.
    kinds: Vec<LooseKind>,
    /// The union it is matched through, when it has several.
    union: Option<TypeId>,
}

impl FunctionEmitter<'_> {
    /// How `lhs == rhs` compares.
    pub(super) fn loose_rule(&self, lhs: &Operand, rhs: &Operand) -> Result<LooseRule, EmitError> {
        let (Some(left), Some(right)) = (self.loose_side(lhs)?, self.loose_side(rhs)?) else {
            return Ok(LooseRule::Erased);
        };
        Ok(match (left.kinds.as_slice(), right.kinds.as_slice()) {
            ([one], [other]) if left.union.is_none() && right.union.is_none() => {
                LooseRule::Kinds(*one, *other)
            }
            _ => LooseRule::Arms(left, right),
        })
    }

    /// The kinds `operand` can hold; `None` when a value of it has no typed rule.
    fn loose_side(&self, operand: &Operand) -> Result<Option<LooseSide>, EmitError> {
        let of_one = |kind| LooseSide {
            kinds: vec![kind],
            union: None,
        };
        if let Operand::Const(constant) = operand {
            return Ok(constant_kind(constant).map(of_one));
        }
        let ty = self.operand_ty(operand)?;
        Ok(match operand_kinds(self.mir, ty) {
            Some(kinds) if kinds.len() == 1 => Some(LooseSide { kinds, union: None }),
            // The enum may declare the arms in another order than this use of it:
            // `string | number` is stored as the `T | string` of a generic record.
            Some(_) => self.concrete_union_members(ty).and_then(|arms| {
                let kinds = arms
                    .iter()
                    .filter_map(|arm| operand_kinds(self.mir, *arm))
                    .flatten()
                    .collect::<Vec<_>>();
                (kinds.len() == arms.len()).then_some(LooseSide {
                    kinds,
                    union: Some(ty),
                })
            }),
            None => None,
        })
    }

    /// Writes `lhs == rhs`, or its negation, as `rule` says.
    pub(super) fn write_loose_equality(
        &self,
        rule: &LooseRule,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let equal = match rule {
            LooseRule::Erased => {
                let call = format!(
                    "smelt_js_loose_eq({}, {})",
                    self.erase(lhs)?.looked_at().delimited(),
                    self.erase(rhs)?.looked_at().delimited()
                );
                return Ok(if negated {
                    RustExpr::loose(format!("!{call}"))
                } else {
                    RustExpr::atom(call)
                });
            }
            LooseRule::Kinds(left_kind, right_kind) => {
                let left = self.operand_expr(lhs)?;
                let right = self.operand_expr(rhs)?;
                // Beside another kind, a number or a boolean is compared by
                // value and the others through a reference.
                let value = |kind: LooseKind, text: &RustExpr| {
                    if left_kind == right_kind
                        || matches!(kind, LooseKind::Number | LooseKind::Bool)
                    {
                        text.as_binary_operand()
                    } else {
                        text.looked_at().into_string()
                    }
                };
                RustExpr::loose(pair_equality(
                    *left_kind,
                    &value(*left_kind, &left),
                    *right_kind,
                    &value(*right_kind, &right),
                ))
            }
            LooseRule::Arms(left, right) => self.write_loose_arms(left, right, lhs, rhs)?,
        };
        Ok(Self::negated_if(negated, equal))
    }

    /// The `match` that compares each arm of `lhs` with each arm of `rhs`.
    fn write_loose_arms(
        &self,
        left: &LooseSide,
        right: &LooseSide,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        const LEFT: &str = "smelt_loose_l";
        const RIGHT: &str = "smelt_loose_r";
        let pattern = |side: &LooseSide, index: usize, binding: &str| {
            side.union.map_or_else(
                || binding.to_owned(),
                |ty| format!("{}::M{index}({binding})", self.union_name(ty)),
            )
        };
        let mut arms = Vec::new();
        for (left_index, left_kind) in left.kinds.iter().enumerate() {
            for (right_index, right_kind) in right.kinds.iter().enumerate() {
                let equal = pair_equality(
                    *left_kind,
                    &arm_value(*left_kind, LEFT),
                    *right_kind,
                    &arm_value(*right_kind, RIGHT),
                );
                arms.push(format!(
                    "({}, {}) => {equal}",
                    pattern(left, left_index, LEFT),
                    pattern(right, right_index, RIGHT),
                ));
            }
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_loose_left = {}; let smelt_loose_right = {}; match (&smelt_loose_left, &smelt_loose_right) {{ {} }} }}",
            self.operand_expr(lhs)?.delimited(),
            self.operand_expr(rhs)?.delimited(),
            arms.join(", "),
        )))
    }
}
