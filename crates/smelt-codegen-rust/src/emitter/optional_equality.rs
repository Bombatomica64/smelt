//! JavaScript's equality of two values of one type of which one or both may be
//! absent (`maybe === maybe`, `a.limit == b.limit`), and the search of a list
//! for a value by the same rule (`rows.includes(row)`).
//!
//! Requirements. Behaviour: present scalars compare as JavaScript compares
//! them, so `NaN` equals nothing under `===` and itself under `includes`; two
//! objects are equal when they are one object; `===` tells `null` from
//! `undefined` and `==` does not (Node-parity fixtures
//! `optional_scalar_equality`, `optional_reference_equality`). Type
//! preservation: neither side is erased, a union compares arm by arm.
//!
//! `BinOp::Eq` is not answered here: `toEqual` compares by it, and there `NaN`
//! is equal to `NaN` and two objects are equal by their contents.

use super::*;
use crate::loose_equality::{LooseKind, operand_kinds};
use crate::rust::RustExpr;

/// The names a comparison binds references to its two present values to.
const LEFT: &str = "smelt_left_value";
/// See [`LEFT`].
const RIGHT: &str = "smelt_right_value";

/// How two present values of one type compare.
enum PresentEquality {
    /// Rust's own `==` on the values answers as JavaScript does.
    Native,
    /// One test per way both values can be equal: a pattern for each value,
    /// binding [`LEFT`] and [`RIGHT`], and the test of the bound values.
    Arms(Vec<(String, String, String)>),
}

/// Which absences a value may have: `undefined`, then `null`.
type Absences = (bool, bool);

/// No absence.
const PRESENT: Absences = (false, false);
/// Both absences.
const BOTH: Absences = (true, true);

impl FunctionEmitter<'_> {
    /// `lhs === rhs` or `lhs == rhs` (or a negation) over an optional pair of one
    /// type; `None` for any other operator or pair.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only the four source equalities compare here"
    )]
    pub(super) fn optional_pair_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (strict, negated) = match op {
            smelt_hir::BinOp::JsStrictEq => (true, false),
            smelt_hir::BinOp::JsStrictNotEq => (true, true),
            smelt_hir::BinOp::JsLooseEq => (false, false),
            smelt_hir::BinOp::JsLooseNotEq => (false, true),
            _ => return Ok(None),
        };
        let (left_ty, right_ty) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        let ((left_base, left), (right_base, right)) =
            (self.peel_absences(left_ty), self.peel_absences(right_ty));
        if left == PRESENT && right == PRESENT {
            return Ok(None);
        }
        let scalar = crate::loose_equality::is_optional_scalar_pair(self.mir, left_ty, right_ty);
        // `==` between two unions crosses their arms (`1 == "1"`).
        if !strict && !scalar {
            return Ok(None);
        }
        // A present value of one arm of the other side's union is compared as
        // that union. A literal keeps the form it has.
        let is_literal = |operand: &Operand| matches!(operand, Operand::Const(_));
        let base = if left_base == right_base {
            left_base
        } else if is_literal(lhs) || is_literal(rhs) {
            return Ok(None);
        } else if right == PRESENT && self.union_has_member(left_base, right_base) {
            left_base
        } else if left == PRESENT && self.union_has_member(right_base, left_base) {
            right_base
        } else if !self.is_bare_absent(left_base)
            && !self.is_bare_absent(right_base)
            && (self.has_dynamic_shape(left_base) || self.has_dynamic_shape(right_base))
        {
            // An `unknown`, or another union, may hold any value of the other side.
            return self.erased_strict_equality(lhs, rhs, negated).map(Some);
        } else {
            return Ok(None);
        };
        // Two functions compare by the keys of their own rule.
        if matches!(self.mir.types.get(base), Some(Type::Function(_))) {
            return Ok(None);
        }
        let Some(equality) = self.present_equality(base, false) else {
            if self.concrete_union_members(base).is_none() && !self.has_dynamic_shape(base) {
                return Ok(None);
            }
            // A type parameter, or an arm without a typed test: the erased
            // values compare, as two present ones do.
            return self.erased_strict_equality(lhs, rhs, negated).map(Some);
        };
        // Both sides take one spelling: `Option<Option<T>>`, whose `None` is
        // `undefined` and `Some(None)` is `null`, when `===` has to tell the two
        // apart, else `Option<T>`.
        let apart = strict
            && (left == BOTH
                || right == BOTH
                || (left != right && left != PRESENT && right != PRESENT));
        let side = |operand: &Operand, held: Absences| -> Result<RustExpr, EmitError> {
            if held == PRESENT {
                let present = self.value_at_type(operand, base)?;
                let value = present.delimited();
                return Ok(RustExpr::chain(if apart {
                    format!("Some(Some({value}))")
                } else {
                    format!("Some({value})")
                }));
            }
            let value = self.operand_value_place_expr(operand)?;
            Ok(match (apart, held) {
                (true, (true, false)) => value.cloned_value().postfix(".map(Some)"),
                (true, (false, true)) => {
                    RustExpr::chain(format!("Some({})", value.cloned_value().delimited()))
                }
                (false, (true, true)) => value.cloned_value().postfix(".flatten()"),
                _ => value,
            })
        };
        let (left_text, right_text) = (side(lhs, left)?, side(rhs, right)?);
        Ok(Some(match equality {
            PresentEquality::Native => {
                let sign = if negated { "!=" } else { "==" };
                RustExpr::loose(format!(
                    "{} {sign} {}",
                    left_text.as_binary_operand(),
                    right_text.as_binary_operand()
                ))
            }
            PresentEquality::Arms(arms) => Self::negated_if(
                negated,
                RustExpr::atom(Self::optional_match(
                    &format!("&{}", left_text.tight()),
                    &format!("&{}", right_text.tight()),
                    &arms,
                    apart,
                )),
            ),
        }))
    }

    /// `lhs === rhs`, or its negation, over the erased values.
    fn erased_strict_equality(
        &self,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let (left, right) = (self.erase(lhs)?, self.erase(rhs)?);
        Ok(Self::negated_if(
            negated,
            left.postfix(self.carrier_format(
                self.carrier()?,
                format_args!(".js_strict_eq(&{})", right.tight()),
            )),
        ))
    }

    /// The test that the list element `smelt_item`, a reference to a value of
    /// `item_ty`, is the value `smelt_needle` of the same type, as `includes`
    /// (`nan_equal`) and `indexOf` compare them. `None` where Rust's own `==` on
    /// the two answers that, and for a type compared elsewhere.
    ///
    /// Python's `in` compares by contents, which `==` does.
    pub(super) fn member_test(
        &self,
        item_ty: TypeId,
        nan_equal: bool,
    ) -> Result<Option<String>, EmitError> {
        if !self.indexes_utf16() {
            return Ok(None);
        }
        let (base, absences) = self.peel_absences(item_ty);
        if absences == PRESENT {
            if self.is_plain_handle(base) {
                return Ok(None);
            }
            let (left, right) = (RustExpr::path("smelt_item"), RustExpr::path("smelt_needle"));
            return Ok(self.identity_test(base, &left, &right));
        }
        let arms = match self.present_equality(base, nan_equal) {
            Some(PresentEquality::Native) => return Ok(None),
            Some(PresentEquality::Arms(arms)) => arms,
            None if self.list_item_uses_same_value_zero(base) => vec![(
                LEFT.to_owned(),
                RIGHT.to_owned(),
                self.carrier_format(self.carrier()?, format_args!("{LEFT}.same_js_key({RIGHT})")),
            )],
            None => return Ok(None),
        };
        Ok(Some(Self::optional_match(
            "smelt_item",
            "&smelt_needle",
            &arms,
            absences == BOTH,
        )))
    }

    /// Whether a value of type `needle` is one a list of the optional type
    /// `item` can hold: an absence, a present value, or one arm of its union.
    pub(super) fn is_optional_item_value(&self, item: TypeId, needle: TypeId) -> bool {
        let (base, absences) = self.peel_absences(item);
        let (needle_base, _) = self.peel_absences(needle);
        absences != PRESENT
            && (base == needle_base
                || self.is_bare_absent(needle_base)
                || self.union_has_member(base, needle_base))
    }

    /// The type `ty` has when present, and the absences it may have.
    fn peel_absences(&self, ty: TypeId) -> (TypeId, Absences) {
        let (base, undefined, null) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        (base, (undefined, null))
    }

    /// How two present values of type `ty` compare, `NaN` with itself as
    /// `nan_equal` says; `None` for a type whose values have no typed test (an
    /// erased value, a tuple, a function).
    ///
    /// A union compares arm by arm. One object can be held in two arms of
    /// record types, which no pair of arms would find equal, so a union with
    /// more than one arm of objects has no typed test either.
    fn present_equality(&self, ty: TypeId, nan_equal: bool) -> Option<PresentEquality> {
        let native = format!("{LEFT} == {RIGHT}");
        let test = |arm: TypeId| match operand_kinds(self.mir, arm).as_deref() {
            Some([LooseKind::Number]) if nan_equal => Some(format!(
                "{LEFT} == {RIGHT} || ({LEFT}.is_nan() && {RIGHT}.is_nan())"
            )),
            Some([_]) => Some(native.clone()),
            _ if self.is_plain_handle(arm) => Some(native.clone()),
            _ => self.identity_test(arm, &RustExpr::path(LEFT), &RustExpr::path(RIGHT)),
        };
        if let Some(members) = self.concrete_union_members(ty) {
            let objects = members
                .iter()
                .filter(|arm| operand_kinds(self.mir, **arm).is_none())
                .count();
            if objects > 1 {
                return None;
            }
            let name = union::union_name(ty);
            return members
                .iter()
                .enumerate()
                .map(|(index, arm)| {
                    Some((
                        format!("{name}::M{index}({LEFT})"),
                        format!("{name}::M{index}({RIGHT})"),
                        test(*arm)?,
                    ))
                })
                .collect::<Option<Vec<_>>>()
                .map(PresentEquality::Arms);
        }
        let whole = test(ty)?;
        Some(if whole == native {
            PresentEquality::Native
        } else {
            PresentEquality::Arms(vec![(LEFT.to_owned(), RIGHT.to_owned(), whole)])
        })
    }

    /// Whether `ty` is a class handle whose own `==` compares the cells.
    fn is_plain_handle(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if self.context.is_reference_class(*name)
                    && !self.context.is_widened_class(*name)
                    && !self.context.structural_views().retargets(*name)
        )
    }

    /// Whether `left` and `right`, references to two objects of type `ty`, are
    /// one object; `None` for a type without an identity to read.
    fn identity_test(&self, ty: TypeId, left: &RustExpr, right: &RustExpr) -> Option<String> {
        if matches!(self.mir.types.get(ty), Some(Type::Function(_))) {
            let (left_key, right_key) = (
                self.function_reference_key(left, ty).ok()?,
                self.function_reference_key(right, ty).ok()?,
            );
            return Some(if self.context.demand().has(Need::FunctionIdentity) {
                format!(
                    "smelt_function_identity_of({left_key}) == smelt_function_identity_of({right_key})"
                )
            } else {
                format!("({left_key}) == ({right_key})")
            });
        }
        let (left_identity, right_identity) = (
            self.reference_identity_expr(left, ty)?,
            self.reference_identity_expr(right, ty)?,
        );
        Some(format!(
            "{} == {}",
            left_identity.as_binary_operand(),
            right_identity.as_binary_operand()
        ))
    }

    /// The `match` that answers whether two references to optional values hold
    /// equal ones, each present pair by its arm of `arms`. `apart` says that the
    /// values are `Option<Option<T>>`, `null` being the inner `None`.
    fn optional_match(
        left: &str,
        right: &str,
        arms: &[(String, String, String)],
        apart: bool,
    ) -> String {
        let (open, close) = if apart {
            ("Some(Some(", "))")
        } else {
            ("Some(", ")")
        };
        let present = arms
            .iter()
            .map(|(left_arm, right_arm, test)| {
                format!("({open}{left_arm}{close}, {open}{right_arm}{close}) => {test}, ")
            })
            .collect::<Vec<_>>()
            .concat();
        let absent = if apart {
            "(None, None) | (Some(None), Some(None))"
        } else {
            "(None, None)"
        };
        format!("match ({left}, {right}) {{ {present}{absent} => true, _ => false }}")
    }

    /// `text`, or its negation.
    fn negated_if(negated: bool, text: RustExpr) -> RustExpr {
        if negated {
            RustExpr::loose(format!("!({})", text.delimited()))
        } else {
            text
        }
    }
}
