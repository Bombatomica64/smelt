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
//! `==` between objects of which one may be `null` and the other `undefined`:
//! `loose_absent_objects`.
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

/// The patterns of a value that has these absences: `{}` stands for the name a
/// present value is bound to, and an absent one carries the runtime test that
/// tells whether an erased value is that absence.
fn absence_patterns(held: Absences) -> Vec<(&'static str, Option<&'static str>)> {
    const UNDEFINED: Option<&str> = Some("smelt_unknown_is_undefined");
    const NULL: Option<&str> = Some("smelt_unknown_is_null");
    match held {
        PRESENT => vec![("", None)],
        (true, false) => vec![("Some({})", None), ("None", UNDEFINED)],
        (false, true) => vec![("Some({})", None), ("None", NULL)],
        BOTH => vec![
            ("Some(Some({}))", None),
            ("Some(None)", NULL),
            ("None", UNDEFINED),
        ],
    }
}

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
        dest_ty: TypeId,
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
        if !strict && !scalar {
            // `==` between two unions crosses their arms (`1 == "1"`).
            if !crate::loose_equality::is_optional_object_pair(self.mir, left_ty, right_ty) {
                return Ok(None);
            }
            if left_base != right_base || self.present_equality(left_base, false).is_none() {
                return self
                    .loose_object_equality(lhs, rhs, negated, dest_ty)
                    .map(Some);
            }
        }
        // Two values that are erased already compare as they are.
        if strict && self.renders_erased(left_base)? && self.renders_erased(right_base)? {
            return self
                .carrier_pair_equality((lhs, left), (rhs, right), negated)
                .map(Some);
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
        // A function that is there may be a borrowed parameter, with no handle to
        // wrap: the two compare by the keys of their own rule.
        if (left == PRESENT || right == PRESENT)
            && matches!(self.mir.types.get(base), Some(Type::Function(_)))
        {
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

    /// `lhs == rhs`, or its negation, over two objects that may be absent and
    /// have no one typed test: they are both absent, or `===` holds.
    fn loose_object_equality(
        &self,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let absent = |operand: &Operand| -> Result<String, EmitError> {
            let (_, held) = self.peel_absences(self.operand_ty(operand)?);
            let value = self.operand_value_place_expr(operand)?;
            Ok(if held == BOTH {
                format!(
                    "!matches!({value}, Some(Some(_)))",
                    value = value.delimited()
                )
            } else {
                format!("{value}.is_none()", value = value.tight())
            })
        };
        let (left, right) = (absent(lhs)?, absent(rhs)?);
        let same = self.binary_expr(smelt_hir::BinOp::JsStrictEq, lhs, rhs, dest_ty)?;
        Ok(Self::negated_if(
            negated,
            RustExpr::loose(format!(
                "({left} && {right}) || {same}",
                same = same.as_binary_operand()
            )),
        ))
    }

    /// `lhs === rhs`, or its negation, over two values whose present form is the
    /// carrier, at least one of which may be absent: two present values compare
    /// by reference, and an absent one equals a present one that holds the same
    /// absence.
    fn carrier_pair_equality(
        &self,
        lhs: (&Operand, Absences),
        rhs: (&Operand, Absences),
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let mut scrutinees = Vec::new();
        // The reference each present value is read through.
        let mut reference = |(operand, held): (&Operand, Absences), name: &str| {
            let place = format!("&{}", self.operand_value_place_expr(operand)?.tight());
            Ok::<_, EmitError>(if held == PRESENT {
                place
            } else {
                scrutinees.push(place);
                name.to_owned()
            })
        };
        let (left, right) = (reference(lhs, LEFT)?, reference(rhs, RIGHT)?);
        let receiver = left.strip_prefix('&').unwrap_or(&left);
        let mut arms = Vec::new();
        let mut never = false;
        for (left_pattern, left_absence) in absence_patterns(lhs.1) {
            for (right_pattern, right_absence) in absence_patterns(rhs.1) {
                let test = match (left_absence, right_absence) {
                    (None, None) => self.carrier_format(
                        self.carrier()?,
                        format_args!("{receiver}.js_strict_eq({right})"),
                    ),
                    (None, Some(is_absent)) => format!("{is_absent}({left})"),
                    (Some(is_absent), None) => format!("{is_absent}({right})"),
                    (Some(one), Some(other)) if one == other => "true".to_owned(),
                    (Some(_), Some(_)) => {
                        never = true;
                        continue;
                    }
                };
                let patterns = [
                    left_pattern.replace("{}", LEFT),
                    right_pattern.replace("{}", RIGHT),
                ];
                arms.push(match &patterns {
                    [only, none] | [none, only] if none.is_empty() => format!("{only} => {test}"),
                    [one, other] => format!("({one}, {other}) => {test}"),
                });
            }
        }
        if never {
            arms.push("_ => false".to_owned());
        }
        let scrutinee = match scrutinees.as_slice() {
            [only] => only.clone(),
            several => format!("({})", several.join(", ")),
        };
        Ok(Self::negated_if(
            negated,
            RustExpr::atom(format!("match {scrutinee} {{ {} }}", arms.join(", "))),
        ))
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
                self.same_value_zero(base, &RustExpr::path(LEFT), RIGHT)?,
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

    /// The test that `left` and `right`, references to two values of `ty`, are
    /// one value to `includes`.
    ///
    /// A type parameter has no key equality of its own unless the class keeps a
    /// map by it, so two of its values meet erased.
    pub(super) fn same_value_zero(
        &self,
        ty: TypeId,
        left: &RustExpr,
        right: &str,
    ) -> Result<String, EmitError> {
        let carrier = self.carrier()?;
        if !self.is_lifted_type_param(ty) || self.has_key_equality(ty) {
            return Ok(self.carrier_format(
                carrier,
                format_args!("{}.same_js_key({right})", left.parenthesized_if_needed()),
            ));
        }
        self.meet_erased(ty, left, right, "same_js_key")
    }

    /// The test a search for `smelt_needle` applies to each item of type `ty`,
    /// `smelt_item` being a reference to it; `strict` for JavaScript's `===`,
    /// which `indexOf` asks and `NaN` never passes.
    pub(super) fn item_is_needle(&self, ty: TypeId, strict: bool) -> Result<String, EmitError> {
        let item = RustExpr::path("smelt_item");
        if strict && self.is_lifted_type_param(ty) && !self.has_key_equality(ty) {
            return self.meet_erased(ty, &item, "&smelt_needle", "js_strict_eq");
        }
        self.same_value_zero(ty, &item, "&smelt_needle")
    }

    /// `method` of the erased `left` and `right`, references to values of `ty`.
    fn meet_erased(
        &self,
        ty: TypeId,
        left: &RustExpr,
        right: &str,
        method: &str,
    ) -> Result<String, EmitError> {
        let own = self.erase_rendered(&left.cloned_value(), ty)?;
        let other =
            self.erase_rendered(&RustExpr::atom(format!("({right})")).cloned_value(), ty)?;
        Ok(self.carrier_format(
            self.carrier()?,
            format_args!("({}).{method}(&{})", own.delimited(), other.tight()),
        ))
    }

    /// Whether the type parameter `ty` is one the class of this method keeps a
    /// map by, whose `impl` bounds it by `SmeltJsKeyEq`.
    fn has_key_equality(&self, ty: TypeId) -> bool {
        let Some(&Type::TypeParam { name }) = self.mir.types.get(ty) else {
            return false;
        };
        let (HirOrigin::ClassMethod { class, .. } | HirOrigin::ClassConstructor { class, .. }) =
            self.function.origin
        else {
            return false;
        };
        crate::classes::find_class(self.mir, class).is_some_and(|declared| {
            crate::map_key_params::class_type_param_used_as_map_key(self.mir, declared, name)
        })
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
            let name = self.union_name(ty);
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
