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
//! Objects of two types (a record and a class instance it was not built from)
//! compare by identity too, each read at its own type: neither is rebuilt as
//! the other. A record that names what it was built from has its own rule
//! (`emitter::function_identity_eq`).
//!
//! `==` between objects of which one may be `null` and the other `undefined`:
//! `loose_absent_objects`.
//!
//! `BinOp::Eq` is not answered here: `toEqual` compares by it, and there `NaN`
//! is equal to `NaN` and two objects are equal by their contents.

use smelt_hir::{BinOp, Type, TypeId};
use smelt_mir::{Constant, HirOrigin, Operand};

use super::super::FunctionEmitter;
use super::super::object_equality::may_differ_from_itself;
use super::super::python_equality::same_object_text;
use super::Operation;
use super::identity::Identity;
use crate::EmitError;
use crate::loose_equality::{LooseKind, operand_kinds};
use crate::rust::RustExpr;

/// The names a comparison binds references to its two present values to.
const LEFT: &str = "smelt_left_value";
/// See [`LEFT`].
const RIGHT: &str = "smelt_right_value";

/// How two values compare of which one or both may be absent.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) enum OptionalPair {
    /// Never equal: no value of one type is one of the other, and one side is
    /// always there.
    Never,
    /// By reference, both being erased when they are there.
    Carried(Absences, Absences),
    /// As the erased values.
    Erased {
        /// Whether by `Object.is`.
        is_same_value: bool,
    },
    /// Present values by their rule, and absent ones by which absence they are.
    Sides {
        /// The present type of the left side.
        left: TypeId,
        /// The present type of the right side.
        right: TypeId,
        /// How two present values compare.
        present: PresentEquality,
        /// Whether `null` and `undefined` are told apart.
        is_strict: bool,
    },
    /// Both absent, or equal by the `===` this holds.
    AbsentOr(Box<Operation>),
}

impl OptionalPair {
    /// Whether neither side is erased for the comparison.
    pub(super) fn is_typed(&self) -> bool {
        match self {
            Self::Never => true,
            Self::Carried(..) | Self::Erased { .. } => false,
            Self::Sides { present, .. } => match present {
                PresentEquality::Native | PresentEquality::Never => true,
                PresentEquality::Tested(test) => test.is_typed(),
                PresentEquality::Arms { tests, .. } => tests.iter().all(ValueTest::is_typed),
            },
            Self::AbsentOr(same) => {
                matches!(&**same, Operation::Equality(rule) if rule.is_typed())
            }
        }
    }
}

/// How two present values compare.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) enum PresentEquality {
    /// Rust's own `==` on the values answers as JavaScript does.
    Native,
    /// They are never equal.
    Never,
    /// By this test.
    Tested(ValueTest),
    /// Arm by arm of the union they are of, each pair by its test.
    Arms {
        /// The union.
        union: TypeId,
        /// The test of each arm.
        tests: Vec<ValueTest>,
    },
}

/// The test of two present values, bound to [`LEFT`] and [`RIGHT`].
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) enum ValueTest {
    /// Rust's own `==`.
    Native,
    /// Two numbers.
    Number(NumberRule),
    /// Two objects, by where the identity of each is read.
    Objects(Identity, Identity),
    /// Two stored functions of this type.
    Functions(TypeId),
    /// Two erased values, or keys, of this type, as `includes` compares them.
    Key(TypeId),
    /// Nothing is equal.
    Never,
}

impl ValueTest {
    /// Whether neither value is erased for the test.
    const fn is_typed(&self) -> bool {
        match self {
            Self::Native | Self::Number(_) | Self::Functions(_) | Self::Never => true,
            Self::Objects(one, other) => one.is_typed() && other.is_typed(),
            Self::Key(_) => false,
        }
    }
}

/// How two present numbers compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum NumberRule {
    /// `===`: `NaN` equals nothing.
    Strict,
    /// `includes` (SameValueZero): `NaN` equals `NaN`.
    ZeroesEqual,
    /// `Object.is` (SameValue): `NaN` equals `NaN`, and `0` is not `-0`.
    ZeroesApart,
}

impl NumberRule {
    /// The test of the numbers bound to [`LEFT`] and [`RIGHT`].
    fn test(self) -> String {
        let nan = format!("({LEFT}.is_nan() && {RIGHT}.is_nan())");
        match self {
            Self::Strict => format!("{LEFT} == {RIGHT}"),
            Self::ZeroesEqual => format!("{LEFT} == {RIGHT} || {nan}"),
            Self::ZeroesApart => format!(
                "{nan} || ({LEFT} == {RIGHT} && {LEFT}.is_sign_negative() == {RIGHT}.is_sign_negative())"
            ),
        }
    }
}

/// Which absences a value may have: `undefined`, then `null`.
pub(in crate::emitter) type Absences = (bool, bool);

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

/// Whether two values with these absences may both be absent and yet differ, one
/// being `null` and the other `undefined`.
fn tell_absences_apart(left: Absences, right: Absences) -> bool {
    left == BOTH || right == BOTH || (left != right && left != PRESENT && right != PRESENT)
}

impl FunctionEmitter<'_> {
    /// How `lhs === rhs`, `lhs == rhs` or `Object.is(lhs, rhs)` (or a negation)
    /// compares an optional pair of one type; `None` for any other operator or
    /// pair, and for an `Object.is` that has no two absences to tell apart.
    pub(super) fn optional_pair_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<OptionalPair>, EmitError> {
        let is_same_value = matches!(op, BinOp::StrictEq | BinOp::StrictNotEq);
        let is_strict = is_same_value || matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq);
        if !is_strict && !matches!(op, BinOp::JsLooseEq | BinOp::JsLooseNotEq) {
            return Ok(None);
        }
        let (left_ty, right_ty) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        let ((left_base, left), (right_base, right)) =
            (self.peel_absences(left_ty), self.peel_absences(right_ty));
        if left == PRESENT && right == PRESENT
            || is_same_value
                && left_base == right_base
                && !tell_absences_apart(left, right)
                && !self.needs_number_rule(left_base, [lhs, rhs])
        {
            return Ok(None);
        }
        let is_scalar = crate::loose_equality::is_optional_scalar_pair(self.mir, left_ty, right_ty);
        if !is_strict && !is_scalar {
            // `==` between two unions crosses their arms (`1 == "1"`).
            if !crate::loose_equality::is_optional_object_pair(self.mir, left_ty, right_ty) {
                return Ok(None);
            }
            if left_base != right_base
                || self
                    .present_equality(left_base, NumberRule::Strict)
                    .is_none()
            {
                let same = self.operation(BinOp::JsStrictEq, lhs, rhs, dest_ty)?;
                return Ok(Some(OptionalPair::AbsentOr(Box::new(same))));
            }
        }
        // Two values that are erased already compare as they are.
        if is_strict
            && !is_same_value
            && self.renders_erased(left_base)?
            && self.renders_erased(right_base)?
        {
            return Ok(Some(OptionalPair::Carried(left, right)));
        }
        let base = if left_base == right_base {
            left_base
        } else if let Some(held) = self.shared_base(
            (lhs, left_base, left),
            (rhs, right_base, right),
            is_same_value,
        ) {
            held
        } else {
            return self.mixed_pair_rule(
                (lhs, left_base, left),
                (rhs, right_base, right),
                (is_same_value, is_strict),
            );
        };
        // A function that is there may be a borrowed parameter, with no handle to
        // wrap: the two compare by the keys of their own rule.
        if (left == PRESENT || right == PRESENT)
            && matches!(self.mir.types.get(base), Some(Type::Function(_)))
        {
            return Ok(None);
        }
        let numbers = if is_same_value {
            NumberRule::ZeroesApart
        } else {
            NumberRule::Strict
        };
        if let Some(present) = self.present_equality(base, numbers) {
            return Ok(Some(OptionalPair::Sides {
                left: base,
                right: base,
                present,
                is_strict,
            }));
        }
        // A type parameter, or an arm without a typed test: the erased values
        // compare, as two present ones do.
        let is_carried =
            self.concrete_union_members(base).is_some() || self.has_dynamic_shape(base);
        Ok(is_carried.then_some(OptionalPair::Erased { is_same_value }))
    }

    /// The union one side is of, when the other holds a present value of one of
    /// its arms: the two compare as that union. A literal keeps the form it has.
    fn shared_base(
        &self,
        (lhs, left_base, left): (&Operand, TypeId, Absences),
        (rhs, right_base, right): (&Operand, TypeId, Absences),
        is_same_value: bool,
    ) -> Option<TypeId> {
        let is_literal = |operand: &Operand| matches!(operand, Operand::Const(_));
        if is_same_value && self.never_one_value(left_base, right_base)
            || is_literal(lhs)
            || is_literal(rhs)
        {
            None
        } else if right == PRESENT && self.union_has_member(left_base, right_base) {
            Some(left_base)
        } else if left == PRESENT && self.union_has_member(right_base, left_base) {
            Some(right_base)
        } else {
            None
        }
    }

    /// How two values of different types compare of which one may be absent.
    fn mixed_pair_rule(
        &self,
        (lhs, left_base, left): (&Operand, TypeId, Absences),
        (rhs, right_base, right): (&Operand, TypeId, Absences),
        (is_same_value, is_strict): (bool, bool),
    ) -> Result<Option<OptionalPair>, EmitError> {
        let sides = |present| OptionalPair::Sides {
            left: left_base,
            right: right_base,
            present,
            is_strict: true,
        };
        if is_same_value && self.never_one_value(left_base, right_base) {
            // The same only when both are absent in one way.
            return Ok(Some(if left == PRESENT || right == PRESENT {
                OptionalPair::Never
            } else {
                sides(PresentEquality::Never)
            }));
        }
        if matches!(lhs, Operand::Const(_)) || matches!(rhs, Operand::Const(_)) {
            return Ok(None);
        }
        if !self.is_bare_absent(left_base)
            && !self.is_bare_absent(right_base)
            && (self.has_dynamic_shape(left_base) || self.has_dynamic_shape(right_base))
        {
            // An `unknown`, or another union, may hold any value of the other side.
            return Ok(Some(OptionalPair::Erased { is_same_value }));
        }
        if !is_strict || !self.is_object_pair(left_base, right_base) {
            return Ok(None);
        }
        if self.renders_erased(left_base)? || self.renders_erased(right_base)? {
            return Ok(Some(OptionalPair::Erased { is_same_value }));
        }
        // Each is read at its own type. Types whose values have no identity to
        // read never hold one object.
        let test = match (
            self.identity_beside(left_base, right_base),
            self.identity_beside(right_base, left_base),
        ) {
            (Some(one), Some(other)) => ValueTest::Objects(one, other),
            _ => ValueTest::Never,
        };
        Ok(Some(sides(PresentEquality::Tested(test))))
    }

    /// Whether `Object.is` of two values of type `base` can differ from Rust's
    /// `==`: two numbers may both be `NaN`, or `0` and `-0`. A literal that is
    /// neither says they are not.
    fn needs_number_rule(&self, base: TypeId, operands: [&Operand; 2]) -> bool {
        let is_ordinary = |operand: &Operand| match operand {
            Operand::Const(Constant::Float(number)) => !number.is_nan() && *number != 0.0_f64,
            Operand::Const(Constant::Int(number)) => *number != 0,
            Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => false,
        };
        matches!(self.mir.types.get(base), Some(Type::Float))
            && !operands.into_iter().any(is_ordinary)
    }

    /// Whether these are types of values, not of an absence, for which `typeof`
    /// always answers differently.
    fn never_one_value(&self, left: TypeId, right: TypeId) -> bool {
        if self.is_bare_absent(left) || self.is_bare_absent(right) {
            return false;
        }
        self.static_typeof_text(left)
            .zip(self.static_typeof_text(right))
            .is_some_and(|(one, other)| one != other)
    }

    /// Whether values of these two types, when present, are objects compared by
    /// which object they are; two functions compare by their own rule.
    fn is_object_pair(&self, left: TypeId, right: TypeId) -> bool {
        let is_function = |ty| matches!(self.mir.types.get(ty), Some(Type::Function(_)));
        self.is_reference_type(left)
            && self.is_reference_type(right)
            && !(is_function(left) && is_function(right))
    }

    /// Writes the equality, or its negation, that `pair` decides.
    pub(super) fn write_optional_pair(
        &self,
        pair: &OptionalPair,
        (lhs, rhs): (&Operand, &Operand),
        negated: bool,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match pair {
            OptionalPair::Never => {
                self.after_stray_reads(&[lhs, rhs], RustExpr::path(negated.to_string()))
            }
            OptionalPair::Carried(left, right) => {
                self.carrier_pair_equality((lhs, *left), (rhs, *right), negated)
            }
            OptionalPair::Erased {
                is_same_value: true,
            } => {
                let same = self.write_erased_equality(BinOp::StrictEq, lhs, rhs)?;
                Ok(Self::negated_if(negated, same))
            }
            OptionalPair::Erased {
                is_same_value: false,
            } => self.erased_strict_equality(lhs, rhs, negated),
            OptionalPair::Sides {
                left,
                right,
                present,
                is_strict,
            } => self.sides_equality([(lhs, *left), (rhs, *right)], present, *is_strict, negated),
            OptionalPair::AbsentOr(same) => {
                self.loose_object_equality(same, lhs, rhs, negated, dest_ty)
            }
        }
    }

    /// The equality, or its negation, of two sides: each an operand with the
    /// type it has when present and the absences it may have. Two present values
    /// compare by `equality`.
    fn sides_equality(
        &self,
        sides: [(&Operand, TypeId); 2],
        equality: &PresentEquality,
        strict: bool,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let absences = |(operand, _): (&Operand, TypeId)| {
            self.operand_ty(operand).map(|ty| self.peel_absences(ty).1)
        };
        let [lhs, rhs] = sides;
        let (left, right) = (absences(lhs)?, absences(rhs)?);
        // Both sides take one spelling: `Option<Option<T>>`, whose `None` is
        // `undefined` and `Some(None)` is `null`, when `===` has to tell the two
        // apart, else `Option<T>`.
        let apart = strict && tell_absences_apart(left, right);
        let is_native = *equality == PresentEquality::Native;
        let side = |(operand, base): (&Operand, TypeId),
                    held: Absences|
         -> Result<RustExpr, EmitError> {
            if held == PRESENT {
                let present = self.value_at_type(operand, base)?;
                let mut value = present.delimited().to_owned();
                // A test calls methods of the number, so its type is spelled.
                if !is_native
                    && matches!(self.mir.types.get(base), Some(Type::Float))
                    && matches!(operand, Operand::Const(Constant::Float(number)) if number.is_finite())
                {
                    value.push_str("_f64");
                }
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
        // Beside a value that is always there, the optional is looked at where it is.
        let in_place = |(present, base): (&Operand, TypeId), optional: &Operand, held| {
            if !is_native || apart || !matches!(held, (true, false) | (false, true)) {
                return Ok(None);
            }
            let Some(value) = self.held_in_place(present, base)? else {
                return Ok(None);
            };
            let place = self.operand_value_place_expr(optional)?.read_in_place();
            Ok::<_, EmitError>(Some((value, place.postfix(".as_ref()"))))
        };
        let looked_at = match (left, right) {
            (PRESENT, held) => in_place(lhs, rhs.0, held)?,
            (held, PRESENT) => in_place(rhs, lhs.0, held)?.map(|(value, place)| (place, value)),
            _ => None,
        };
        let (left_text, right_text) = match looked_at {
            Some(texts) => texts,
            None => (side(lhs, left)?, side(rhs, right)?),
        };
        if is_native {
            let sign = if negated { "!=" } else { "==" };
            return Ok(RustExpr::loose(format!(
                "{} {sign} {}",
                left_text.as_binary_operand(),
                right_text.as_binary_operand()
            )));
        }
        Ok(Self::negated_if(
            negated,
            RustExpr::atom(Self::optional_match(
                &format!("&{}", left_text.tight()),
                &format!("&{}", right_text.tight()),
                &self.equal_arms(equality)?,
                apart,
            )),
        ))
    }

    /// `lhs == rhs`, or its negation, over two objects that may be absent and
    /// have no one typed test: they are both absent, or `===` holds.
    fn loose_object_equality(
        &self,
        same: &Operation,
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
        let same_text = self.write_operation(same, BinOp::JsStrictEq, (lhs, rhs), dest_ty)?;
        Ok(Self::negated_if(
            negated,
            RustExpr::loose(format!(
                "({left} && {right}) || {same}",
                same = same_text.as_binary_operand()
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
        // The place of each present value, and the reference it is read through.
        let mut reference = |(operand, held): (&Operand, Absences), name: &str| {
            let place = self.operand_value_place_expr(operand)?.tight().into_owned();
            let borrowed = format!("&{place}");
            Ok::<_, EmitError>(if held == PRESENT {
                (place, borrowed)
            } else {
                scrutinees.push(borrowed);
                (name.to_owned(), name.to_owned())
            })
        };
        let (receiver, left) = reference(lhs, LEFT)?;
        let (_, right) = reference(rhs, RIGHT)?;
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
            left.inspected().postfix(self.carrier_format(
                self.carrier()?,
                format_args!(".js_strict_eq(&{})", right.inspected().tight()),
            )),
        ))
    }

    /// The test that the list element `smelt_item`, a reference to a value of
    /// `item_ty`, is the value `smelt_needle` of the same type, as `includes`
    /// (`nan_equal`) and `indexOf` compare them. `None` where Rust's own `==` on
    /// the two answers that, and for a type compared elsewhere.
    ///
    /// Python's `in` compares by contents, which `==` does.
    pub(in crate::emitter) fn member_test(
        &self,
        item_ty: TypeId,
        nan_equal: bool,
    ) -> Result<Option<String>, EmitError> {
        let Some(equality) = self.member_equality(item_ty, nan_equal) else {
            return Ok(None);
        };
        let (_, absences) = self.peel_absences(item_ty);
        if let PresentEquality::Tested(test) = &equality
            && absences == PRESENT
        {
            let (left, right) = (RustExpr::path("smelt_item"), RustExpr::path("smelt_needle"));
            return self.write_value_test(test, &left, &right).map(Some);
        }
        Ok(Some(Self::optional_match(
            "smelt_item",
            "&smelt_needle",
            &self.equal_arms(&equality)?,
            absences == BOTH,
        )))
    }

    /// How a search compares two present items of a list of `item_ty`
    /// ([`Self::member_test`]).
    fn member_equality(&self, item_ty: TypeId, nan_equal: bool) -> Option<PresentEquality> {
        if !self.indexes_utf16() {
            return None;
        }
        let (base, absences) = self.peel_absences(item_ty);
        if absences == PRESENT {
            return if self.is_plain_handle(base) {
                None
            } else {
                self.object_test(base).map(PresentEquality::Tested)
            };
        }
        let numbers = if nan_equal {
            NumberRule::ZeroesEqual
        } else {
            NumberRule::Strict
        };
        match self.present_equality(base, numbers) {
            Some(PresentEquality::Native) => None,
            None if self.list_item_uses_same_value_zero(base) => {
                Some(PresentEquality::Tested(ValueTest::Key(base)))
            }
            decided => decided,
        }
    }

    /// The test that `left` and `right`, references to two values of `ty`, are
    /// one value to `includes`.
    ///
    /// A type parameter has no key equality of its own unless the class keeps a
    /// map by it, so two of its values meet erased.
    pub(in crate::emitter) fn same_value_zero(
        &self,
        ty: TypeId,
        left: &RustExpr,
        right: &str,
    ) -> Result<String, EmitError> {
        if !self.is_lifted_type_param(ty) || self.has_key_equality(ty) {
            let left = left.parenthesized_if_needed();
            return self.is_same_item(ty, &left, right);
        }
        self.meet_erased(ty, left, right, "same_key")
    }

    /// The test that `left` and `right`, references to two values of `ty`, are one
    /// item of a list. In Python they are equal or the same object, which a union
    /// is asked by the member it holds; its `==` takes a `nan` for itself.
    pub(in crate::emitter) fn is_same_item(
        &self,
        ty: TypeId,
        left: &str,
        right: &str,
    ) -> Result<String, EmitError> {
        let members = crate::stdlib::is_python(self.mir)
            .then(|| self.concrete_union_members(ty))
            .flatten();
        let Some(members) = members else {
            return self.keyed_text(ty, format_args!("{left}.same_key({right})"));
        };
        let is_handle = |name| self.context.is_reference_class(name);
        let union = self.union_name(ty);
        let arms: Vec<_> = members
            .iter()
            .enumerate()
            .filter(|(_, member)| {
                let kind = self.mir.types.get(**member);
                kind.is_some_and(|kind| may_differ_from_itself(self.mir, is_handle, kind))
            })
            .map(|(at, _)| {
                let same = same_object_text(LEFT, RIGHT);
                format!("({union}::M{at}({LEFT}), {union}::M{at}({RIGHT})) => {same}, ")
            })
            .collect();
        Ok(if arms.is_empty() {
            format!("{left} == {right}")
        } else {
            let arms = arms.concat();
            format!("{left} == {right} || match ({left}, {right}) {{ {arms}_ => false }}")
        })
    }

    /// The test a search for `smelt_needle` applies to each item of type `ty`,
    /// `smelt_item` being a reference to it; `strict` for JavaScript's `===`,
    /// which `indexOf` asks and `NaN` never passes.
    pub(in crate::emitter) fn item_is_needle(
        &self,
        ty: TypeId,
        strict: bool,
    ) -> Result<String, EmitError> {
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
    /// map by, whose `impl` bounds it by `SmeltKey`.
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
            crate::classes::keys_js_map(self.mir, self.context, declared, name)
        })
    }

    /// Whether a value of type `needle` is one a list of the optional type
    /// `item` can hold: an absence, a present value, one arm of its union, or an
    /// object it holds as another record type.
    pub(in crate::emitter) fn is_optional_item_value(&self, item: TypeId, needle: TypeId) -> bool {
        let (base, absences) = self.peel_absences(item);
        let (needle_base, _) = self.peel_absences(needle);
        absences != PRESENT
            && (base == needle_base
                || self.is_bare_absent(needle_base)
                || self.union_has_member(base, needle_base)
                || self.keeps_identity_at(needle_base, base))
    }

    /// The type `ty` has when present, and the absences it may have.
    fn peel_absences(&self, ty: TypeId) -> (TypeId, Absences) {
        let (base, undefined, null) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        (base, (undefined, null))
    }

    /// How two present values of type `ty` compare, numbers by the rule
    /// `numbers`; `None` for a type whose values have no typed test (an
    /// erased value, a tuple).
    ///
    /// A union compares arm by arm. One object can be held in two arms of
    /// record types, which no pair of arms would find equal, so a union with
    /// more than one arm of objects has no typed test either.
    fn present_equality(&self, ty: TypeId, numbers: NumberRule) -> Option<PresentEquality> {
        let test = |arm: TypeId| match operand_kinds(self.mir, arm).as_deref() {
            Some([LooseKind::Number]) if numbers != NumberRule::Strict => {
                Some(ValueTest::Number(numbers))
            }
            Some([_]) => Some(ValueTest::Native),
            _ if self.is_plain_handle(arm) => Some(ValueTest::Native),
            _ => self.object_test(arm),
        };
        if let Some(members) = self.concrete_union_members(ty) {
            let objects = members
                .iter()
                .filter(|arm| operand_kinds(self.mir, **arm).is_none())
                .count();
            if objects > 1 {
                return None;
            }
            let tests = members
                .iter()
                .map(|arm| test(*arm))
                .collect::<Option<_>>()?;
            return Some(PresentEquality::Arms { union: ty, tests });
        }
        let own = test(ty)?;
        Some(if matches!(own, ValueTest::Native) {
            PresentEquality::Native
        } else {
            PresentEquality::Tested(own)
        })
    }

    /// Whether two objects of type `ty` are one: `None` for a type without an
    /// identity to read.
    fn object_test(&self, ty: TypeId) -> Option<ValueTest> {
        if matches!(self.mir.types.get(ty), Some(Type::Function(_))) {
            return Some(ValueTest::Functions(ty));
        }
        let identity = self.identity(ty)?;
        Some(ValueTest::Objects(identity.clone(), identity))
    }

    /// The ways two present values can be equal: a pattern for each, and the
    /// test of the values the patterns bind.
    fn equal_arms(
        &self,
        equality: &PresentEquality,
    ) -> Result<Vec<(String, String, String)>, EmitError> {
        let (left, right) = (RustExpr::path(LEFT), RustExpr::path(RIGHT));
        let whole = |test: &ValueTest| {
            let text = self.write_value_test(test, &left, &right)?;
            Ok(vec![(LEFT.to_owned(), RIGHT.to_owned(), text)])
        };
        match equality {
            PresentEquality::Native => whole(&ValueTest::Native),
            PresentEquality::Tested(test) => whole(test),
            PresentEquality::Never => {
                Ok(vec![("_".to_owned(), "_".to_owned(), "false".to_owned())])
            }
            PresentEquality::Arms { union, tests } => {
                let name = self.union_name(*union);
                tests
                    .iter()
                    .enumerate()
                    .map(|(index, test)| {
                        Ok((
                            format!("{name}::M{index}({LEFT})"),
                            format!("{name}::M{index}({RIGHT})"),
                            self.write_value_test(test, &left, &right)?,
                        ))
                    })
                    .collect()
            }
        }
    }

    /// Writes `test` of `left` and `right`, references to two present values.
    fn write_value_test(
        &self,
        test: &ValueTest,
        left: &RustExpr,
        right: &RustExpr,
    ) -> Result<String, EmitError> {
        Ok(match test {
            ValueTest::Native => format!("{LEFT} == {RIGHT}"),
            ValueTest::Number(rule) => rule.test(),
            ValueTest::Never => "false".to_owned(),
            ValueTest::Objects(one, other) => self
                .write_same_identity((left, one), (right, other))?
                .into_string(),
            ValueTest::Functions(ty) => self
                .write_stored_functions_equality(left, right, *ty)?
                .into_string(),
            ValueTest::Key(ty) => self.same_value_zero(*ty, left, RIGHT)?,
        })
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
    pub(super) fn negated_if(negated: bool, text: RustExpr) -> RustExpr {
        if negated {
            RustExpr::loose(format!("!({})", text.delimited()))
        } else {
            text
        }
    }
}
