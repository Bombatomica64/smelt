//! `===`, `==`, `Object.is` and Python's `==`, with their negations.
//!
//! [`EqualityRule`] is decided from the types of the operands: what of the two
//! values is compared, and in which form both are when they are. A rule for a
//! pair that one of the languages treats apart (a record built from a function,
//! an element that may be missing) stands before the rules for any pair.
//!
//! [`BinOp::Eq`] is equality by contents, which `toEqual` asks, and the `==` of
//! two primitives. [`BinOp::JsStrictEq`] is `===`, [`BinOp::StrictEq`] is
//! `Object.is`, [`BinOp::JsLooseEq`] is `==` across kinds.

use smelt_hir::{Absence, BinOp, Type, TypeId, UnknownKind};
use smelt_mir::{Constant, Operand, Place};

use super::super::FunctionEmitter;
use super::super::function_identity_eq::TokenRule;
use super::super::generic_scrutinee::ParameterAbsence;
use super::super::python_equality::ContainerEquality;
use super::super::python_value::PythonValueEquality;
use super::identity::Identity;
use super::loose::LooseRule;
use super::optional_pair::OptionalPair;
use super::{Operation, Side};
use crate::EmitError;
use crate::classes::{NominalStorage, type_holds_function};
use crate::deep_equality::Scope;
use crate::rust::RustExpr;

/// What an equality compares.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) enum EqualityRule {
    /// Python's own equality of values without one static type.
    PythonValue(PythonValueEquality),
    /// Two Python containers of different types, item by item.
    PythonContainers(ContainerEquality),
    /// Two numbers, either of which may be the hole that stands for `undefined`:
    /// two holes are equal, `NaN` is equal to nothing.
    NumbersOrHoles,
    /// Whether a value of a type parameter is the absent value.
    ParameterAbsence(ParameterAbsence),
    /// Which object two values are, one a record that names what it was built
    /// from.
    Tokens(TokenRule),
    /// Two values that may be absent.
    OptionalPair(OptionalPair),
    /// `==` across kinds.
    Loose(LooseRule),
    /// Whether the element read on this side is missing.
    MissingElement(Side),
    /// Which function each side is, either of which may be absent.
    OptionalFunctions,
    /// Which object each side is, both of which may be absent.
    OptionalObjects(Identity, Identity),
    /// Which object each side is, one of which may be absent.
    OptionalObject {
        /// The side that may be absent.
        optional: Side,
        /// Where the identity of its present value is read.
        held: Identity,
        /// Where the identity of the other is read.
        bare: Identity,
    },
    /// Whether an optional is absent, by this test.
    Absence {
        /// The optional side.
        optional: Side,
        /// The test.
        test: AbsenceTest,
    },
    /// Whether an optional holds a value with the contents of the other side.
    HoldsContents(Side),
    /// Whether an optional holds the other side, by Rust's `==` of two options.
    Holds(Side),
    /// The same for all values.
    Constant {
        /// Whether they are equal.
        is_equal: bool,
        /// Whether the operands are read all the same: a read may throw.
        is_read: bool,
    },
    /// Whether the erased value on this side is absent.
    ErasedAbsence(Side, NullishTest),
    /// Whether the number on this side is the hole that stands for `undefined`.
    NumberHole(Side),
    /// Whether the union on this side holds the other value in this arm.
    UnionArm {
        /// The side of the union.
        union: Side,
        /// The arm.
        arm: usize,
    },
    /// The two erased values, by the rule of the operator.
    Erased,
    /// Two numbers by `Object.is`.
    SameNumber,
    /// Two functions by their keys.
    FunctionKeys,
    /// Two functions by the handle they share.
    FunctionHandles,
    /// Which object each side is.
    Objects(Identity, Identity),
    /// The text on this side with the constant on the other.
    TextConstant(Side),
    /// Two values of one type by their contents.
    Contents,
    /// The contents of the two erased values.
    ErasedContents,
    /// Rust's `==`, the value on this side converted to the type of the other.
    Converted(Side),
}

impl EqualityRule {
    /// Whether neither side is erased for the comparison, whatever its type.
    ///
    /// The rules that read the contents of the values depend on the type
    /// ([`FunctionEmitter::contents_stay_typed`]) and say no here.
    pub(in crate::emitter) fn is_typed(&self) -> bool {
        match self {
            Self::PythonValue(_)
            | Self::PythonContainers(_)
            | Self::NumbersOrHoles
            | Self::MissingElement(_)
            | Self::Holds(_)
            | Self::Constant { .. }
            | Self::NumberHole(_)
            | Self::SameNumber
            | Self::FunctionHandles
            | Self::TextConstant(_) => true,
            Self::OptionalPair(pair) => pair.is_typed(),
            Self::Objects(one, other)
            | Self::OptionalObjects(one, other)
            | Self::OptionalObject {
                held: one,
                bare: other,
                ..
            } => one.is_typed() && other.is_typed(),
            Self::Absence { test, .. } => match test {
                AbsenceTest::Constant(_)
                | AbsenceTest::Missing
                | AbsenceTest::Present
                | AbsenceTest::MissingInEither
                | AbsenceTest::MissingInside => true,
                AbsenceTest::Tagged { .. } | AbsenceTest::TaggedInside(_) => false,
            },
            Self::ParameterAbsence(_)
            | Self::Tokens(_)
            | Self::Loose(_)
            | Self::OptionalFunctions
            | Self::HoldsContents(_)
            | Self::ErasedAbsence(..)
            | Self::UnionArm { .. }
            | Self::Erased
            | Self::FunctionKeys
            | Self::Contents
            | Self::ErasedContents
            | Self::Converted(_) => false,
        }
    }
}

/// Which absent values an erased value is tested for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum NullishTest {
    /// Either.
    Either,
    /// `null`.
    Null,
    /// `undefined`.
    Undefined,
}

impl NullishTest {
    /// The test for `absence` where `===` tells the two apart, else for either.
    const fn of(is_strict: bool, absence: Absence) -> Self {
        match (is_strict, absence) {
            (false, _) => Self::Either,
            (true, Absence::Null | Absence::Declined) => Self::Null,
            (true, Absence::Undefined) => Self::Undefined,
        }
    }

    /// Whether it asks for `absence`.
    pub(in crate::emitter) const fn asks_for(self, absence: Absence) -> bool {
        matches!(
            (self, absence),
            (Self::Either, _)
                | (Self::Null, Absence::Null | Absence::Declined)
                | (Self::Undefined, Absence::Undefined)
        )
    }

    /// The pattern of the erased value.
    pub(in crate::emitter) const fn pattern(self) -> &'static str {
        match self {
            Self::Either => "SmeltUnknown::Null | SmeltUnknown::Undefined",
            Self::Null => "SmeltUnknown::Null",
            Self::Undefined => "SmeltUnknown::Undefined",
        }
    }
}

/// Whether an optional value is an absent one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum AbsenceTest {
    /// It always is, or never.
    Constant(bool),
    /// It is `None`.
    Missing,
    /// It is not `None`: the present value of a `null | undefined` is `null`.
    Present,
    /// `None` or `Some(None)`, of a type with both absences.
    MissingInEither,
    /// `Some(None)`: the inner absence, `null`.
    MissingInside,
    /// The present value is erased, and may be an absent one itself.
    Tagged {
        /// Whether `None` is one of those asked for.
        or_missing: bool,
        /// The absent values asked for.
        tag: NullishTest,
    },
    /// The same of a type with both absences.
    TaggedInside(NullishTest),
}

/// Whether `op` tells `null` from `undefined`.
const fn is_strict(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::StrictEq | BinOp::StrictNotEq | BinOp::JsStrictEq | BinOp::JsStrictNotEq
    )
}

/// Whether `op` is `===` or `!==`.
const fn is_js_strict(op: BinOp) -> bool {
    matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq)
}

/// Whether `op` is `Object.is`, or its negation.
const fn is_same_value(op: BinOp) -> bool {
    matches!(op, BinOp::StrictEq | BinOp::StrictNotEq)
}

/// The absent value the constant `operand` is.
const fn constant_absence(operand: &Operand) -> Option<Absence> {
    match operand {
        Operand::Const(Constant::None) => Some(Absence::Null),
        Operand::Const(Constant::Undefined) => Some(Absence::Undefined),
        Operand::Const(Constant::Declined) => Some(Absence::Declined),
        Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => None,
    }
}

impl FunctionEmitter<'_> {
    /// How the equality `lhs op rhs` is computed.
    pub(super) fn equality_operation(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Operation, EmitError> {
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        if let Some(rule) = self.declined_rule((lhs, left), (rhs, right)) {
            return Ok(Operation::Equality(rule));
        }
        if let Some(rule) = self.python_equality_rule(op, lhs, rhs)? {
            return Ok(Operation::Equality(rule));
        }
        if self.may_both_be_holes(op, (lhs, left), (rhs, right)) {
            return Ok(Operation::Equality(EqualityRule::NumbersOrHoles));
        }
        if let Some(operation) = self.integer_operation(op, lhs, rhs)? {
            return Ok(operation);
        }
        if let Some(rule) = self.absent_or_named_rule(op, lhs, rhs, dest_ty)? {
            return Ok(Operation::Equality(rule));
        }
        // The other rules of a fixed-width integer are arithmetic.
        if let Some(rule) = self.fixed_int_rule(op, lhs, rhs)? {
            return Ok(Operation::FixedInt(rule));
        }
        if let Some(rule) = self.optional_side_rule(op, lhs, rhs)? {
            return Ok(Operation::Equality(rule));
        }
        if let Some(rule) = self.erased_side_rule(op, lhs, rhs)? {
            return Ok(Operation::Equality(rule));
        }
        if let Some(rule) = self.strict_rule(op, lhs, rhs)? {
            return Ok(Operation::Equality(rule));
        }
        if let Some(rule) = self.contents_equality_rule(op, lhs, rhs)? {
            return Ok(Operation::Equality(rule));
        }
        Ok(Operation::Infix(
            self.numeric_comparison_infix(op, left, right, dest_ty)?
                .unwrap_or(super::Infix::OWN),
        ))
    }

    /// Whether a value is [`Absence::Declined`]: its layer is outside every other, so
    /// the optional itself says, whatever it holds.
    fn declined_rule(
        &self,
        (lhs, left): (&Operand, TypeId),
        (rhs, right): (&Operand, TypeId),
    ) -> Option<EqualityRule> {
        let (optional, asked) = match (constant_absence(lhs), constant_absence(rhs)) {
            (_, Some(Absence::Declined)) => (Side::Left, left),
            (Some(Absence::Declined), _) => (Side::Right, right),
            _ => return None,
        };
        matches!(
            self.mir.types.get(asked),
            Some(Type::Optional(_, Absence::Declined))
        )
        .then_some(EqualityRule::Absence {
            optional,
            test: AbsenceTest::Missing,
        })
    }

    /// Python's equality of a pair that has a rule of its own.
    fn python_equality_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<EqualityRule>, EmitError> {
        if let Some(rule) = self.python_value_rule(op, lhs, rhs)? {
            return Ok(Some(EqualityRule::PythonValue(rule)));
        }
        Ok(self
            .python_container_rule(op, self.operand_ty(lhs)?, self.operand_ty(rhs)?)
            .map(EqualityRule::PythonContainers))
    }

    /// The rules of a pair that is told apart by more than its types: a value
    /// that may be absent, or that names another object.
    fn absent_or_named_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<EqualityRule>, EmitError> {
        if let Some(absence) = self.parameter_absence(op, lhs, rhs)? {
            return Ok(Some(EqualityRule::ParameterAbsence(absence)));
        }
        if let Some(rule) = self.token_rule(op, self.operand_ty(lhs)?, self.operand_ty(rhs)?) {
            return Ok(Some(EqualityRule::Tokens(rule)));
        }
        if let Some(pair) = self.optional_pair_rule(op, lhs, rhs, dest_ty)? {
            return Ok(Some(EqualityRule::OptionalPair(pair)));
        }
        Ok(if matches!(op, BinOp::JsLooseEq | BinOp::JsLooseNotEq) {
            Some(EqualityRule::Loose(self.loose_rule(lhs, rhs)?))
        } else {
            None
        })
    }

    /// Whether both operands are JavaScript numbers that may be the hole
    /// (`smelt_number_hole`, the `undefined` a missing element of a `number[]`
    /// reads as). A constant never is one. A hole is one bit pattern of `NaN`
    /// that arithmetic never produces, so a computed `NaN` equals nothing still.
    fn may_both_be_holes(
        &self,
        op: BinOp,
        (lhs, left): (&Operand, TypeId),
        (rhs, right): (&Operand, TypeId),
    ) -> bool {
        let may_be_hole = |operand: &Operand, ty| {
            matches!(self.mir.types.get(ty), Some(Type::Float))
                && !matches!(operand, Operand::Const(_))
        };
        (is_js_strict(op) || matches!(op, BinOp::Eq | BinOp::NotEq))
            && self.indexes_utf16()
            && may_be_hole(lhs, left)
            && may_be_hole(rhs, right)
    }

    /// The side that reads an element which is compared with the absent value.
    ///
    /// Without `noUncheckedIndexedAccess` TypeScript gives `rec[k]` the type of
    /// the values, so the comparison looks `false` for every key, while a missing
    /// one reads `undefined`: whether it is there is what the source asks. A
    /// value type that has an absence of its own keeps the tests of that value,
    /// which see a present `undefined`. A missing element is never `null`, so
    /// `=== null` is not asked here.
    fn missing_element_side(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<Side>, EmitError> {
        let is_loose = matches!(op, BinOp::Eq | BinOp::NotEq);
        if !is_loose && !is_js_strict(op) {
            return Ok(None);
        }
        let is_asked_for = |operand: &Operand| match constant_absence(operand) {
            Some(Absence::Undefined) => true,
            Some(Absence::Null | Absence::Declined) => is_loose,
            None => false,
        };
        let side = if is_asked_for(rhs) {
            Side::Left
        } else if is_asked_for(lhs) {
            Side::Right
        } else {
            return Ok(None);
        };
        let (read, _) = side.of(lhs, rhs);
        if !matches!(read.place(), Some(Place::Index { .. })) {
            return Ok(None);
        }
        let element = self.operand_ty(read)?;
        let is_never_absent = matches!(
            self.mir.types.get(element),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::Variants(_)
                    | Type::List(_)
                    | Type::Dict(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Class { .. }
            )
        ) && !self.type_contains_unknown(element)
            && !self.is_erased_class_type(element);
        Ok((is_never_absent && self.element_read_may_miss(read, element)?).then_some(side))
    }

    /// `lhs op rhs` as the question whether an element is there, where it is
    /// one ([`Self::missing_element_side`]).
    pub(in crate::emitter) fn element_presence_comparison_expr(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        self.missing_element_side(op, lhs, rhs)?
            .map(|side| self.write_missing_element(side.of(lhs, rhs).0, op.is_negated_equality()))
            .transpose()
    }

    /// The rules of a pair of which a side may be missing or absent.
    fn optional_side_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<EqualityRule>, EmitError> {
        if let Some(side) = self.missing_element_side(op, lhs, rhs)? {
            return Ok(Some(EqualityRule::MissingElement(side)));
        }
        if let (Some((_, may_left)), Some((_, may_right))) =
            (self.function_slot(lhs)?, self.function_slot(rhs)?)
            && (may_left || may_right)
        {
            return Ok(Some(EqualityRule::OptionalFunctions));
        }
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        let held = (self.optional_inner_ty(left), self.optional_inner_ty(right));
        if held == (None, None) {
            return Ok(None);
        }
        if is_same_value(op)
            && let Some(rule) = self.optional_objects_rule((left, right), held)
        {
            return Ok(Some(rule));
        }
        // No Rust equality is known of a type parameter: an optional one compares
        // by its value, as the bare one does.
        let sides = [left, right];
        if !sides.iter().any(|ty| self.is_bare_absent(*ty))
            && sides.iter().any(|ty| {
                matches!(
                    self.mir.types.get(self.flatten_optional_inner(*ty)),
                    Some(Type::TypeParam { .. })
                )
            })
        {
            return Ok(Some(EqualityRule::Erased));
        }
        for side in Side::BOTH {
            let (optional, other) = side.of(lhs, rhs);
            if self.is_bare_absent(self.operand_ty(other)?)
                && let Some(inner) = self.optional_inner_ty(self.operand_ty(optional)?)
            {
                let test =
                    self.absence_test(self.operand_ty(optional)?, inner, other, is_strict(op));
                return Ok(Some(EqualityRule::Absence {
                    optional: side,
                    test,
                }));
            }
        }
        if !is_strict(op) {
            // `===` is not by contents, and `NaN` is not itself to it.
            for side in Side::BOTH {
                let (optional, other) = side.of(lhs, rhs);
                if let Some(inner) = self.optional_inner_ty(self.operand_ty(optional)?)
                    && self.has_js_equality_leaf(inner)
                    && self.operand_ty(other)? == inner
                {
                    return Ok(Some(EqualityRule::HoldsContents(side)));
                }
            }
        }
        Ok(match held {
            (Some(_), None) => Some(EqualityRule::Holds(Side::Left)),
            (None, Some(_)) => Some(EqualityRule::Holds(Side::Right)),
            _ => None,
        })
    }

    /// `Object.is` of two objects of which one or both may be absent: two absent
    /// values are the same, and no object is an absent one.
    fn optional_objects_rule(
        &self,
        (left, right): (TypeId, TypeId),
        held: (Option<TypeId>, Option<TypeId>),
    ) -> Option<EqualityRule> {
        let (left_held, right_held) = (held.0.unwrap_or(left), held.1.unwrap_or(right));
        let one = self.identity_beside(left_held, right_held)?;
        let other = self.identity_beside(right_held, left_held)?;
        Some(match held {
            (Some(_), Some(_)) => EqualityRule::OptionalObjects(one, other),
            (Some(_), None) => EqualityRule::OptionalObject {
                optional: Side::Left,
                held: one,
                bare: other,
            },
            _ => EqualityRule::OptionalObject {
                optional: Side::Right,
                held: other,
                bare: one,
            },
        })
    }

    /// The test that an optional of type `ty`, whose present value is an
    /// `inner`, is the absent value `other`.
    pub(in crate::emitter) fn absence_test(
        &self,
        ty: TypeId,
        inner: TypeId,
        other: &Operand,
        is_strict: bool,
    ) -> AbsenceTest {
        let constant = constant_absence(other);
        if self.is_bare_absent(inner)
            && let Some(absence) = constant
        {
            // `null | undefined`: present is `null`.
            return match (is_strict, absence) {
                (false, _) => AbsenceTest::Constant(true),
                (true, Absence::Null | Absence::Declined) => AbsenceTest::Present,
                (true, Absence::Undefined) => AbsenceTest::Missing,
            };
        }
        if let Some(absence) = constant
            && let Some(test) = self.constant_absence_test(ty, absence, is_strict)
        {
            return test;
        }
        // An erased payload can hold an absent value of its own.
        let is_never = |kind| self.static_tag_check(inner, kind) == Some(false);
        if !self.optional_inner_preserves_erased_singletons(inner)
            || (is_never(UnknownKind::Null) && is_never(UnknownKind::Undefined))
        {
            return AbsenceTest::Missing;
        }
        let absence = constant
            .filter(|asked| *asked == Absence::Undefined)
            .unwrap_or(Absence::Null);
        AbsenceTest::Tagged {
            or_missing: !is_strict || absence == Absence::Undefined,
            tag: NullishTest::of(is_strict, absence),
        }
    }

    /// The test that an optional of type `ty` is `absence`, by the absences its
    /// type has; `None` where its present value decides.
    ///
    /// An optional of one absence holds only that one, so `=== undefined` of a
    /// `T | null` is `false`. The reverse is not decided: `undefined` is also
    /// the tag of every optional the source did not spell (a parameter widened
    /// for a presence test, a value converted in from `unknown`), which may hold
    /// `null`, so `=== null` on it asks whether it is there. One of both is an
    /// `Option<Option<T>>`, `undefined` outside.
    fn constant_absence_test(
        &self,
        ty: TypeId,
        absence: Absence,
        is_strict: bool,
    ) -> Option<AbsenceTest> {
        let (base, undefined, null) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        if self.is_bare_absent(base) {
            return None;
        }
        let tag = NullishTest::of(is_strict, absence);
        // A real Rust generic (`Option<V>` in `impl<V> Slot<V>`) cannot be
        // matched against tags, and its `None` is the absent value.
        if self.optional_inner_preserves_erased_singletons(base)
            && self.renders_erased(base).unwrap_or(true)
        {
            return match (undefined, null) {
                (true, true) => Some(AbsenceTest::TaggedInside(tag)),
                (false, true) => Some(AbsenceTest::Tagged {
                    or_missing: !is_strict || absence == Absence::Null,
                    tag,
                }),
                (_, false) => None,
            };
        }
        Some(match (undefined && null, tag) {
            (true, NullishTest::Either) => AbsenceTest::MissingInEither,
            (true, NullishTest::Undefined) => AbsenceTest::Missing,
            (true, NullishTest::Null) => AbsenceTest::MissingInside,
            (false, NullishTest::Undefined) if self.optional_absence(ty) == Absence::Null => {
                AbsenceTest::Constant(false)
            }
            (false, _) => AbsenceTest::Missing,
        })
    }

    /// The rules of a pair of which a side is absent, or erased.
    fn erased_side_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<EqualityRule>, EmitError> {
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        let absence = |ty| self.mir.types.get(ty).and_then(Type::bare_absence);
        let (left_absence, right_absence) = (absence(left), absence(right));
        if left_absence.is_some() && right_absence.is_some() {
            return Ok(Some(EqualityRule::Constant {
                is_equal: !is_strict(op) || left_absence == right_absence,
                is_read: true,
            }));
        }
        let sides = [
            (Side::Left, left, right_absence),
            (Side::Right, right, left_absence),
        ];
        for (side, ty, asked) in sides {
            let Some(asked_for) = asked else { continue };
            if self.is_never_absent(ty) {
                return Ok(Some(EqualityRule::Constant {
                    is_equal: false,
                    is_read: true,
                }));
            }
            if self.has_dynamic_shape(ty) {
                // Python has one absent value, so either tag is its `None`.
                let tells_apart = is_strict(op) && self.indexes_utf16();
                return Ok(Some(EqualityRule::ErasedAbsence(
                    side,
                    NullishTest::of(tells_apart, asked_for),
                )));
            }
            // `xs[9] === undefined` of a `number[]` reads the hole. It is never
            // `null`, and `===` finds it by the `undefined` constant only.
            let (_, other) = side.of(lhs, rhs);
            let is_hole_asked =
                !is_strict(op) || matches!(other, Operand::Const(Constant::Undefined));
            return Ok(Some(
                if self.indexes_utf16()
                    && matches!(self.mir.types.get(ty), Some(Type::Float))
                    && is_hole_asked
                {
                    EqualityRule::NumberHole(side)
                } else {
                    EqualityRule::Constant {
                        is_equal: false,
                        is_read: false,
                    }
                },
            ));
        }
        if is_js_strict(op) {
            for (union, ty, primitive) in [(Side::Left, left, right), (Side::Right, right, left)] {
                if let Some(arm) = self.primitive_arm(ty, primitive) {
                    return Ok(Some(EqualityRule::UnionArm { union, arm }));
                }
            }
        }
        let is_erased = self.has_dynamic_shape(left) || self.has_dynamic_shape(right);
        Ok(is_erased.then_some(EqualityRule::Erased))
    }

    /// The one arm of `union` that can hold a value of the type `primitive`;
    /// `None` when there is none, or the kind of some arm is only known at run
    /// time.
    fn primitive_arm(&self, union: TypeId, primitive: TypeId) -> Option<usize> {
        let members = self.concrete_union_members(union)?;
        let is_known = members.iter().all(|member| {
            matches!(
                self.mir.types.get(*member),
                Some(
                    Type::String
                        | Type::Float
                        | Type::Bool
                        | Type::BigInt
                        | Type::Symbol
                        | Type::List(_)
                        | Type::Class { .. }
                )
            )
        });
        let is_primitive = matches!(
            self.mir.types.get(primitive),
            Some(Type::String | Type::Float | Type::Bool | Type::Symbol)
        );
        if !is_known || !is_primitive {
            return None;
        }
        members.iter().position(|member| *member == primitive)
    }

    /// Whether `ty` is a union stored in an enum none of whose arms has a value
    /// for `null` or `undefined`. A number has one (the hole), and so may a type
    /// parameter: those are asked at run time.
    fn is_never_absent(&self, ty: TypeId) -> bool {
        self.concrete_union_members(ty).is_some_and(|arms| {
            arms.iter().all(|arm| {
                !matches!(self.mir.types.get(*arm), Some(Type::Float))
                    && self.static_tag_check(*arm, UnknownKind::Undefined) == Some(false)
                    && self.static_tag_check(*arm, UnknownKind::Null) == Some(false)
            })
        })
    }

    /// `===` and `Object.is` of two typed values that are there.
    ///
    /// The two agree on objects, compared by which object they are, and part at
    /// two numbers: `Object.is(NaN, NaN)` is `true` and `Object.is(-0, 0)` is
    /// `false`. A type that keeps no identity never holds one object.
    fn strict_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<EqualityRule>, EmitError> {
        const UNEQUAL: EqualityRule = EqualityRule::Constant {
            is_equal: false,
            is_read: false,
        };
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        if is_strict(op) {
            if is_same_value(op) && self.is_numeric_type(left) && self.is_numeric_type(right) {
                return Ok(Some(EqualityRule::SameNumber));
            }
            let is_function = |ty| matches!(self.mir.types.get(ty), Some(Type::Function(_)));
            if is_function(left) && is_function(right) {
                return Ok(Some(if self.functions_compare_by_key(lhs, rhs)? {
                    EqualityRule::FunctionKeys
                } else if left == right {
                    EqualityRule::FunctionHandles
                } else {
                    UNEQUAL
                }));
            }
            if self.is_reference_type(left) || self.is_reference_type(right) {
                let identities = self
                    .identity_beside(left, right)
                    .zip(self.identity_beside(right, left));
                return Ok(Some(identities.map_or(UNEQUAL, |(one, other)| {
                    EqualityRule::Objects(one, other)
                })));
            }
            // `data === ""` in a body instantiated at a `bigint`.
            if self
                .static_typeof_text(left)
                .zip(self.static_typeof_text(right))
                .is_some_and(|(one, other)| one != other)
            {
                return Ok(Some(UNEQUAL));
            }
        }
        // The text of a constant is compared as it is: a string built to be
        // compared would be dropped at once. One with a lone surrogate is no
        // `Constant::String`, so code units and UTF-8 agree.
        for side in Side::BOTH {
            let (value, constant) = side.of(lhs, rhs);
            if matches!(constant, Operand::Const(Constant::String(_)))
                && !matches!(value, Operand::Const(_))
                && self.mir.types.get(self.operand_ty(value)?) == Some(&Type::String)
            {
                return Ok(Some(EqualityRule::TextConstant(side)));
            }
        }
        Ok(None)
    }

    /// The equality by contents of two values that Rust's `==` does not compare
    /// so.
    fn contents_equality_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<EqualityRule>, EmitError> {
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        if let Some(rule) = self.function_contents_rule(lhs, rhs)? {
            return Ok(Some(rule));
        }
        if left == right {
            // A record with callbacks has no `==` of its own: two of them
            // compare as the objects they are. One compared field by field
            // (`crate::deep_equality`) stays typed.
            let deep = self.context.deep_equality();
            if type_holds_function(self.mir, left, NominalStorage::Followed)
                && !deep.holds_trait_record(self.mir, left, 0)
                && !crate::derive_impls::type_supports_partial_eq(
                    self.mir,
                    self.context,
                    left,
                    &mut Vec::new(),
                )
            {
                return Ok(Some(EqualityRule::ErasedContents));
            }
            if self.has_js_equality_leaf(left) {
                return Ok(Some(EqualityRule::Contents));
            }
        } else if let Some(rule) = self.differing_types_rule(left, right) {
            return Ok(Some(rule));
        }
        let is_erased = matches!(op, BinOp::Eq | BinOp::NotEq)
            && !(self.is_numeric_type(left) && self.is_numeric_type(right))
            && (left != right || self.type_contains_unknown(left));
        Ok(is_erased.then_some(EqualityRule::ErasedContents))
    }

    /// The equality of two values that are functions or hold them. Two
    /// containers of different types may still hold equal values, so those
    /// compare as the objects they are, where a function keeps its identity.
    fn function_contents_rule(
        &self,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<EqualityRule>, EmitError> {
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        let holds = |ty, nominal| type_holds_function(self.mir, ty, nominal);
        let (is_left, is_right) = (
            holds(left, NominalStorage::Opaque),
            holds(right, NominalStorage::Opaque),
        );
        if !is_left && !is_right {
            return Ok(None);
        }
        Ok(Some(if self.functions_compare_by_key(lhs, rhs)? {
            EqualityRule::FunctionKeys
        } else if left == right {
            EqualityRule::Contents
        } else if holds(left, NominalStorage::Followed)
            && holds(right, NominalStorage::Followed)
            && !self.is_function_slot_type(left)
            && !self.is_function_slot_type(right)
            && !self.is_never_equal(left, right)
        {
            EqualityRule::ErasedContents
        } else {
            EqualityRule::Constant {
                is_equal: false,
                is_read: false,
            }
        }))
    }

    /// Whether `ty` is a function, or an optional one.
    fn is_function_slot_type(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Function(_)) => true,
            Some(Type::Optional(inner, _)) => self.is_function_slot_type(*inner),
            _ => false,
        }
    }

    /// The equality of two types of which one holds erased values: the other is
    /// converted to it, so that Rust compares two values of one type.
    fn differing_types_rule(&self, left: TypeId, right: TypeId) -> Option<EqualityRule> {
        if self.is_never_equal(left, right) {
            return Some(EqualityRule::Constant {
                is_equal: false,
                is_read: false,
            });
        }
        let holds_erased = |ty| self.type_contains_unknown(ty) || self.has_dynamic_shape(ty);
        let is_tuple_beside_list = matches!(self.mir.types.get(left), Some(Type::Tuple(_)))
            && matches!(self.mir.types.get(right), Some(Type::List(_)));
        match (holds_erased(left), holds_erased(right)) {
            (true, false) => Some(EqualityRule::Converted(Side::Right)),
            (false, true) if is_tuple_beside_list => Some(EqualityRule::ErasedContents),
            (false, true) => Some(EqualityRule::Converted(Side::Left)),
            _ => None,
        }
    }

    /// Returns whether two static types cannot be equal under JavaScript-style deep equality.
    fn is_never_equal(&self, left: TypeId, right: TypeId) -> bool {
        match (self.mir.types.get(left), self.mir.types.get(right)) {
            (Some(Type::Int | Type::Float), Some(Type::Int | Type::Float)) => false,
            (Some(Type::Optional(left_inner, _)), Some(Type::Optional(right_inner, _))) => {
                self.is_never_equal(*left_inner, *right_inner)
            }
            (Some(Type::Optional(inner, _)), _) => self.is_never_equal(*inner, right),
            (_, Some(Type::Optional(inner, _))) => self.is_never_equal(left, *inner),
            (Some(Type::List(_)), Some(Type::List(_)))
            | (Some(Type::Dict(_, _)), Some(Type::Dict(_, _)))
            | (Some(Type::Set(_)), Some(Type::Set(_))) => false,
            // Two function types are one JavaScript function when an adapter
            // between them shares its source's identity
            // (`functions_compare_by_key`).
            (Some(Type::Function(_)), Some(Type::Function(_))) => false,
            (Some(Type::Tuple(left_items)), Some(Type::Tuple(right_items))) => {
                left_items.len() != right_items.len()
                    || left_items
                        .iter()
                        .zip(right_items.iter())
                        .any(|(left_item, right_item)| self.is_never_equal(*left_item, *right_item))
            }
            // A tuple (e.g. `splitAt`'s `[T[], T[]]`) and a list literal of the
            // same shape are structurally comparable once both are erased to
            // `SmeltUnknown::Array`; they are NOT definitely incompatible. Let the
            // erase-both equality path handle them instead of folding to `false`.
            (Some(Type::Tuple(_)), Some(Type::List(_)))
            | (Some(Type::List(_)), Some(Type::Tuple(_))) => false,
            (
                Some(
                    Type::List(_)
                    | Type::Dict(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Function(_),
                ),
                Some(
                    Type::List(_)
                    | Type::Dict(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Function(_),
                ),
            ) => true,
            (
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
            ) => {
                !matches!(
                    (self.mir.types.get(left), self.mir.types.get(right)),
                    (Some(Type::Int | Type::Float), Some(Type::Int | Type::Float))
                        | (Some(Type::None(_)), Some(Type::None(_)))
                ) && self.mir.types.get(left) != self.mir.types.get(right)
            }
            (
                Some(Type::Class { .. }),
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
            )
            | (
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
                Some(Type::Class { .. }),
            ) => true,
            _ => false,
        }
    }

    /// Writes the equality `lhs op rhs`, or its negation, as `rule` says.
    pub(super) fn write_equality(
        &self,
        rule: &EqualityRule,
        op: BinOp,
        (lhs, rhs): (&Operand, &Operand),
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let negated = op.is_negated_equality();
        match rule {
            EqualityRule::PythonValue(own) => self.write_python_value(*own, lhs, rhs, negated),
            EqualityRule::PythonContainers(own) => {
                self.write_python_containers(own, lhs, rhs, negated)
            }
            EqualityRule::NumbersOrHoles => self.write_numbers_or_holes(lhs, rhs, negated),
            EqualityRule::ParameterAbsence(absence) => {
                self.write_parameter_absence(*absence, lhs, rhs, negated)
            }
            EqualityRule::Tokens(own) => self.write_tokens(*own, lhs, rhs, negated),
            EqualityRule::OptionalPair(pair) => {
                self.write_optional_pair(pair, (lhs, rhs), negated, dest_ty)
            }
            EqualityRule::Loose(own) => self.write_loose_equality(own, lhs, rhs, negated),
            EqualityRule::MissingElement(side) => {
                self.write_missing_element(side.of(lhs, rhs).0, negated)
            }
            EqualityRule::OptionalFunctions => Ok(RustExpr::loose(format!(
                "{} {} {}",
                self.optional_function_key(lhs)?,
                if negated { "!=" } else { "==" },
                self.optional_function_key(rhs)?
            ))),
            EqualityRule::TextConstant(side) => {
                let (value, constant) = side.of(lhs, rhs);
                self.write_text_constant(value, constant, negated)
            }
            EqualityRule::OptionalObjects(..)
            | EqualityRule::OptionalObject { .. }
            | EqualityRule::Absence { .. }
            | EqualityRule::HoldsContents(_)
            | EqualityRule::Holds(_) => self
                .write_optional_side(rule, lhs, rhs)
                .map(|equal| Self::negated_if(negated, equal)),
            EqualityRule::Constant { .. }
            | EqualityRule::ErasedAbsence(..)
            | EqualityRule::NumberHole(_)
            | EqualityRule::UnionArm { .. }
            | EqualityRule::Erased
            | EqualityRule::SameNumber
            | EqualityRule::FunctionKeys
            | EqualityRule::FunctionHandles
            | EqualityRule::Objects(..)
            | EqualityRule::Contents
            | EqualityRule::ErasedContents
            | EqualityRule::Converted(_) => self
                .write_present_equality(rule, op, lhs, rhs)
                .map(|equal| Self::negated_if(negated, equal)),
        }
    }

    /// Writes an equality of which a side may be absent.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the rules of an optional side reach it"
    )]
    fn write_optional_side(
        &self,
        rule: &EqualityRule,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        const HELD: &str = "smelt_value";
        Ok(match rule {
            EqualityRule::OptionalObjects(one, other) => {
                let same = self.write_same_identity(
                    (&RustExpr::path("left"), one),
                    (&RustExpr::path("right"), other),
                )?;
                RustExpr::atom(format!(
                    "match ({}.as_ref(), {}.as_ref()) {{ (Some(left), Some(right)) => {}, (None, None) => true, _ => false }}",
                    self.operand_expr(lhs)?.read_in_place().tight(),
                    self.operand_expr(rhs)?.read_in_place().tight(),
                    same.delimited()
                ))
            }
            EqualityRule::OptionalObject {
                optional,
                held,
                bare,
            } => {
                let (option, other) = optional.of(lhs, rhs);
                let same = self.write_same_identity(
                    (&RustExpr::path(HELD), held),
                    (&self.operand_expr(other)?, bare),
                )?;
                self.operand_expr(option)?.read_in_place().postfix(format!(
                    ".as_ref().is_some_and(|{HELD}| {})",
                    same.delimited()
                ))
            }
            EqualityRule::Absence { optional, test } => {
                // Every test of the absence only looks at the optional.
                let value = self.operand_borrow_expr(optional.of(lhs, rhs).0)?;
                Self::write_absence_test(*test, &value)
            }
            EqualityRule::HoldsContents(side) => {
                let (option, other) = side.of(lhs, rhs);
                let equal = self.structural_leaf_equality_in(
                    &RustExpr::path("smelt_present"),
                    &self.operand_expr(other)?,
                    self.operand_ty(other)?,
                    Scope::Body,
                )?;
                self.operand_expr(option)?.read_in_place().postfix(format!(
                    ".as_ref().is_some_and(|smelt_present| {})",
                    equal.delimited()
                ))
            }
            EqualityRule::Holds(side) => {
                let (option, other) = side.of(lhs, rhs);
                let inner = self
                    .optional_inner_ty(self.operand_ty(option)?)
                    .ok_or_else(|| EmitError::new("an optional side is not optional"))?;
                let optional = self.operand_value_place_expr(option)?;
                let (compared, held_value) = if let Some(held) = self.held_in_place(other, inner)? {
                    (optional.read_in_place().postfix(".as_ref()"), held)
                } else {
                    let value = self.value_at_type(other, inner)?;
                    let held = RustExpr::chain(format!("Some({})", value.delimited()));
                    (optional, held)
                };
                let (place, present) =
                    (compared.as_binary_operand(), held_value.as_binary_operand());
                RustExpr::loose(match side {
                    Side::Left => format!("{place} == {present}"),
                    Side::Right => format!("{present} == {place}"),
                })
            }
            _ => return Err(EmitError::new("not a rule of an optional side")),
        })
    }

    /// `Some(&value)`, the variable or the part `operand` of type `ty` as an optional
    /// reference to it, for a comparison that only looks at it; `None` where `operand`
    /// is no such place, or a copy costs nothing.
    pub(super) fn held_in_place(
        &self,
        operand: &Operand,
        ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if operand.place().is_none() || self.operand_ty(operand)? != ty || self.is_copy_type(ty) {
            return Ok(None);
        }
        let value = self.operand_borrow_expr(operand)?.looked_at();
        Ok(Some(RustExpr::chain(format!(
            "Some({})",
            value.delimited()
        ))))
    }

    /// Writes `test` of the optional `value`.
    pub(in crate::emitter) fn write_absence_test(test: AbsenceTest, value: &RustExpr) -> RustExpr {
        match test {
            AbsenceTest::Constant(answer) => RustExpr::path(answer.to_string()),
            AbsenceTest::Missing => value.postfix(".is_none()"),
            AbsenceTest::Present => value.postfix(".is_some()"),
            AbsenceTest::MissingInEither => {
                value.postfix(".as_ref().map_or(true, Option::is_none)")
            }
            AbsenceTest::MissingInside => {
                RustExpr::atom(format!("matches!({}, Some(None))", value.delimited()))
            }
            AbsenceTest::Tagged { or_missing, tag } => value.postfix(format!(
                ".as_ref().{}|smelt_value| matches!(smelt_value, {}))",
                if or_missing {
                    "map_or(true, "
                } else {
                    "is_some_and("
                },
                tag.pattern()
            )),
            AbsenceTest::TaggedInside(tag) => {
                let absent = match tag {
                    NullishTest::Either => "None | Some(None)",
                    NullishTest::Null => "Some(None)",
                    NullishTest::Undefined => "None",
                };
                RustExpr::atom(format!(
                    "matches!({}.as_ref().map(Option::as_ref), {absent} | Some(Some({})))",
                    value.delimited(),
                    tag.pattern()
                ))
            }
        }
    }

    /// Writes an equality of two values that are there, or erased.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the other rules are written before it is asked"
    )]
    fn write_present_equality(
        &self,
        rule: &EqualityRule,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let native = |left: RustExpr, right: RustExpr| {
            RustExpr::loose(format!(
                "{} == {}",
                left.as_binary_operand(),
                right.as_binary_operand()
            ))
        };
        Ok(match rule {
            EqualityRule::Constant { is_equal, is_read } => {
                let answer = RustExpr::path(is_equal.to_string());
                if *is_read {
                    self.after_stray_reads(&[lhs, rhs], answer)?
                } else {
                    answer
                }
            }
            EqualityRule::ErasedAbsence(side, test) => RustExpr::atom(format!(
                "matches!({}, {})",
                self.erased_nullish_scrutinee(side.of(lhs, rhs).0)?
                    .looked_at()
                    .delimited(),
                test.pattern()
            )),
            EqualityRule::NumberHole(side) => RustExpr::atom(format!(
                "smelt_is_number_hole({})",
                self.operand_expr(side.of(lhs, rhs).0)?.delimited()
            )),
            EqualityRule::UnionArm { union, arm } => {
                let (held, primitive) = union.of(lhs, rhs);
                let text = self.operand_borrow_expr(primitive)?;
                RustExpr::atom(format!(
                    "matches!({}, {}::M{arm}(smelt_held) if *smelt_held == {})",
                    self.operand_borrow_expr(held)?.looked_at().delimited(),
                    self.union_name(self.operand_ty(held)?),
                    // A literal is compared as the text it spells.
                    text.string_literal_token()
                        .unwrap_or(&compared(&text).as_binary_operand()),
                ))
            }
            EqualityRule::Erased => self.write_erased_equality(op, lhs, rhs)?,
            EqualityRule::SameNumber => RustExpr::atom(format!(
                "{{ let smelt_lhs: f64 = {}; let smelt_rhs: f64 = {}; (smelt_lhs.is_nan() && smelt_rhs.is_nan()) || (smelt_lhs == smelt_rhs && (smelt_lhs != 0.0 || smelt_lhs.is_sign_negative() == smelt_rhs.is_sign_negative())) }}",
                self.float_operand_expr(lhs)?.delimited(),
                self.float_operand_expr(rhs)?.delimited()
            )),
            EqualityRule::FunctionKeys => self.write_function_keys_equality(lhs, rhs)?,
            EqualityRule::FunctionHandles => self.write_function_handles_equality(
                &self.operand_expr(lhs)?,
                &self.operand_expr(rhs)?,
                self.operand_ty(lhs)?,
            )?,
            EqualityRule::Objects(one, other) => self.write_same_identity(
                (&self.operand_expr(lhs)?, one),
                (&self.operand_expr(rhs)?, other),
            )?,
            EqualityRule::Contents => self.structural_leaf_equality_in(
                &self.operand_expr(lhs)?,
                &self.operand_expr(rhs)?,
                self.operand_ty(lhs)?,
                Scope::Body,
            )?,
            EqualityRule::ErasedContents => native(self.erase(lhs)?, self.erase(rhs)?),
            EqualityRule::Converted(Side::Right) => native(
                self.operand_expr(lhs)?,
                self.value_at_type(rhs, self.operand_ty(lhs)?)?,
            ),
            EqualityRule::Converted(Side::Left) => native(
                self.value_at_type(lhs, self.operand_ty(rhs)?)?,
                self.operand_expr(rhs)?,
            ),
            _ => return Err(EmitError::new("not a rule of two present values")),
        })
    }

    /// Writes whether the element `read` is missing, or its negation.
    fn write_missing_element(&self, read: &Operand, negated: bool) -> Result<RustExpr, EmitError> {
        let element = self
            .optional_element_read_expr(read, self.operand_ty(read)?)?
            .ok_or_else(|| EmitError::new("an element read that cannot miss was tested"))?;
        Ok(RustExpr::atom(format!(
            "({}).{}()",
            element.delimited(),
            if negated { "is_some" } else { "is_none" }
        )))
    }

    /// Writes [`EqualityRule::NumbersOrHoles`].
    fn write_numbers_or_holes(
        &self,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "{{ let smelt_lhs: f64 = {}; let smelt_rhs: f64 = {}; {}(smelt_lhs == smelt_rhs || (smelt_is_number_hole(smelt_lhs) && smelt_is_number_hole(smelt_rhs))) }}",
            self.float_operand_expr(lhs)?.delimited(),
            self.float_operand_expr(rhs)?.delimited(),
            if negated { "!" } else { "" },
        )))
    }

    /// Writes the comparison of the text `value` with the constant `constant`.
    fn write_text_constant(
        &self,
        value: &Operand,
        constant: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let Operand::Const(Constant::String(text)) = constant else {
            return Err(EmitError::new("a text is compared with a constant"));
        };
        Ok(RustExpr::loose(format!(
            "{} {} {text:?}",
            self.operand_borrow_expr(value)?.parenthesized_if_needed(),
            if negated { "!=" } else { "==" },
        )))
    }

    /// The operand of a nullish test against an erased value, as a
    /// `SmeltUnknown` the `matches!` patterns can name.
    ///
    /// A dynamically shaped union (one with an arm only the erased value
    /// carries, such as `symbol`) is still rendered as its generated union
    /// enum, which has no `SmeltUnknown::Null` arm to match; it is erased first.
    /// An operand already rendered as `SmeltUnknown` is used as is.
    fn erased_nullish_scrutinee(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        let value = self.operand_expr(operand)?;
        if self.renders_erased(ty)? {
            return Ok(value);
        }
        self.erase_rendered(&value, ty)
    }

    /// The equality of `op` between two erased operands, before its negation.
    pub(super) fn write_erased_equality(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        // Both sides are compared through `SmeltUnknown`'s JS-equality impls,
        // so both operands must be genuine `SmeltUnknown` values. `erase()` is
        // idempotent for operands whose Rust representation is already
        // `SmeltUnknown` (`Type::Unknown`, generic type params, erased class
        // types, non-concrete unions), but a CONCRETE union renders as a
        // tagged enum (`SmeltUnionN`) and must be projected via
        // `into_smelt_unknown()` before `same_key`/`js_strict_eq`/`==`
        // resolve. Routing both sides through `erase()` handles that case
        // without special-casing the union arm.
        let lhs_text = self.erase(lhs)?.inspected();
        // `js_strict_eq`/`same_key` take `&SmeltUnknown` and only read it,
        // so an already-erased right-hand side is BORROWED rather than cloned
        // and then borrowed. `erase` on such an operand is the ordinary value
        // read, which appends a `.clone()`; for a string-valued unknown that
        // clone was a refcount bump the comparison never kept.
        let rhs_reference_text = if matches!(
            self.mir.types.get(self.operand_ty(rhs)?),
            Some(Type::Unknown)
        ) {
            self.operand_borrow_expr(rhs)?.looked_at().into_string()
        } else {
            self.erase(rhs)?.inspected().looked_at().into_string()
        };
        Ok(if matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq) {
            // JavaScript `===`/`!==` on erased values: reference identity for
            // objects/arrays/functions, value for primitives, NaN-unequal.
            lhs_text.postfix(self.carrier_format(
                self.carrier()?,
                format_args!(".js_strict_eq({rhs_reference_text})"),
            ))
        } else if matches!(op, BinOp::StrictEq | BinOp::StrictNotEq) {
            // `Object.is` (SameValue): `NaN` equals `NaN` and `0` differs
            // from `-0`, references compare by identity. SameValueZero
            // (`same_key`) would answer `true` for `Object.is(0, -0)`.
            RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "smelt_js_same_value(&{lhs}, {rhs_reference_text})",
                    lhs = lhs_text.tight()
                ),
            ))
        } else {
            // Loose/structural `==`/`!=` on erased values: SmeltUnknown's
            // structural `Eq` (deep), which the `toEqual`/`toStrictEqual`
            // matchers and `isDeepEqual` depend on.
            RustExpr::loose(format!(
                "{lhs_text} == {rhs_text}",
                lhs_text = compared(&self.erase(lhs)?).as_binary_operand(),
                rhs_text = compared(&self.erase(rhs)?).as_binary_operand()
            ))
        })
    }
}

/// `value` as a side of a Rust `==`, which looks at it: the value itself, also where
/// a parameter holds a borrow of it.
fn compared(value: &RustExpr) -> RustExpr {
    value.read_in_place().inspected().referent()
}
