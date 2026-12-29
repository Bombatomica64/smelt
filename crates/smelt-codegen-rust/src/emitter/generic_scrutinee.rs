//! The erased copy a scalar inspection of a lifted type parameter reads.
//!
//! The emitter half of [`crate::generic_inspection`]: `x == null`,
//! `typeof x`, `!x` and `if (x)` on a value typed as a type parameter the
//! emitted Rust carries as a real generic. A `T` is opaque to Rust, so each
//! question is asked of `x.clone().into_smelt_unknown()`, the conversion the
//! `IntoSmeltUnknown` bound of every lifted parameter supplies.
//!
//! Requirements: the copy is a temporary of the one expression that reads it
//! (never bound, stored or returned), so the original value keeps its type
//! and its identity; and the answer is the one the erased rendering of the
//! same function gives, because the erased function receives exactly this
//! conversion of the caller's argument.

use super::operators::{NullishTest, Side};
use super::*;
use crate::generic_inspection::{Absent, absent_only_locals, is_equality, operand_absence};
use crate::rust::RustExpr;

/// Which side of an equality is a value of a type parameter that is tested for
/// the absent value, the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ParameterAbsence {
    /// One this scope spells as the erased value, tested for either absence.
    Erased {
        /// The side of the value.
        value: Side,
    },
    /// One it spells as a Rust generic: its erased copy is tested.
    Generic {
        /// The side of the value.
        value: Side,
        /// The absent values asked for.
        test: NullishTest,
    },
    /// A union with one in an arm, or an optional of it: the arm is asked too.
    InAnArm {
        /// The side of the value.
        value: Side,
        /// The absent values asked for.
        test: NullishTest,
    },
}

impl FunctionEmitter<'_> {
    /// Whether `ty` is a type parameter this scope spells as a Rust generic.
    pub(super) fn is_lifted_type_param(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::TypeParam { name }) if self.current_function_has_type_param(*name)
        )
    }

    /// Whether `ty` is or holds a type parameter this scope spells as a Rust
    /// generic.
    pub(super) fn holds_lifted_type_param(&self, ty: TypeId) -> bool {
        self.is_lifted_type_param(ty)
            || self.mir.types.get(ty).is_some_and(|kind| {
                kind.children()
                    .any(|child| self.holds_lifted_type_param(child))
            })
    }

    /// Whether `ty` is a type parameter this scope spells as the erased value.
    fn is_erased_type_param(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::TypeParam { .. }))
            && !self.is_lifted_type_param(ty)
    }

    /// The erased copy of `operand` when it reads a value (a local, or a
    /// field or element of one) typed as a type parameter this scope spells
    /// as a Rust generic (a free function's own, or its class's), or an
    /// optional of one;
    /// `None` for every other operand, the erased spelling of a type
    /// parameter included (that one already is the carrier).
    pub(super) fn lifted_param_copy(
        &self,
        operand: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.operand_is_lifted_value(operand)? {
            return Ok(None);
        }
        Ok(Some(self.erase(operand)?))
    }

    /// Whether `operand` reads a value typed as a lifted type parameter, or
    /// an optional of one (`T | null | undefined` nests two).
    ///
    /// Asked of the scope, not of a rendering: rendering an erased type
    /// parameter records its erasure, and this is only a question.
    fn operand_is_lifted_value(&self, operand: &Operand) -> Result<bool, EmitError> {
        if matches!(operand, Operand::Const(_)) {
            return Ok(false);
        }
        let ty = self.operand_ty(operand)?;
        let (payload, ..) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        Ok(self.is_lifted_type_param(payload))
    }

    /// Whether `lhs op rhs` asks if a value of a type parameter is the absent
    /// value, a constant or a temporary that only ever holds one; `None` when it
    /// does not.
    ///
    /// A strict test matches the one absent value it names; a loose one
    /// matches both. A type parameter this scope erases takes the loose test too,
    /// where the absent side is a temporary typed as the parameter: compared as
    /// two erased values, `undefined == null` would be false.
    pub(super) fn parameter_absence(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<ParameterAbsence>, EmitError> {
        if !is_equality(op) {
            return Ok(None);
        }
        let is_loose = matches!(op, smelt_hir::BinOp::Eq | smelt_hir::BinOp::NotEq);
        // Cheap exit before the body scan below: no side is such a value.
        let is_erased = is_loose
            && self.is_erased_type_param(self.operand_ty(lhs)?)
            && self.is_erased_type_param(self.operand_ty(rhs)?);
        if !is_erased
            && !self.operand_is_lifted_value(lhs)?
            && !self.operand_is_lifted_value(rhs)?
            && !self.may_be_absent_in_an_arm(self.operand_ty(lhs)?)
            && !self.may_be_absent_in_an_arm(self.operand_ty(rhs)?)
        {
            return Ok(None);
        }
        // Find the absent side first: its temporary is typed `T` too.
        let absent_locals = absent_only_locals(&self.function.locals, &self.function.blocks);
        let (absent, value) = if let Some(absent) = operand_absence(rhs, &absent_locals) {
            (absent, Side::Left)
        } else if let Some(absent) = operand_absence(lhs, &absent_locals) {
            (absent, Side::Right)
        } else {
            return Ok(None);
        };
        if is_erased {
            return Ok(Some(ParameterAbsence::Erased { value }));
        }
        let test = match absent {
            _ if is_loose => NullishTest::Either,
            Absent::Null => NullishTest::Null,
            Absent::Undefined => NullishTest::Undefined,
        };
        let (tested, other) = value.of(lhs, rhs);
        if self.operand_is_lifted_value(tested)? {
            return Ok(Some(ParameterAbsence::Generic { value, test }));
        }
        // Of a union that is no optional the absent side is a value of the same
        // union, and `===` compares the two. `==` asks for either absent value.
        let tested_ty = self.operand_ty(tested)?;
        let is_asked = is_loose
            || matches!(other, Operand::Const(_))
            || matches!(self.mir.types.get(tested_ty), Some(Type::Optional(..)));
        Ok(
            (is_asked && self.may_be_absent_in_an_arm(tested_ty)).then_some(
                ParameterAbsence::InAnArm {
                    value,
                    // Python has one absent value.
                    test: if self.indexes_utf16() {
                        test
                    } else {
                        NullishTest::Either
                    },
                },
            ),
        )
    }

    /// The test `test` of `value`, a value of a lifted type parameter, where it
    /// answers itself, through the bound every type parameter carries: no erased
    /// copy of it is made. Which absent value a `None` is may be a policy of the
    /// parameter ([`super::absence_policy`]), which is then asked instead.
    pub(super) fn absence_it_answers(
        &self,
        value: &Operand,
        test: NullishTest,
    ) -> Result<Option<RustExpr>, EmitError> {
        let of = self.operand_ty(value)?;
        // The `None` of a `T | undefined` answers as `undefined` does.
        let ty = match self.mir.types.get(of) {
            Some(Type::Optional(payload, smelt_hir::Absence::Undefined)) => *payload,
            _ => of,
        };
        let Some(Type::TypeParam { name }) = self.mir.types.get(ty) else {
            return Ok(None);
        };
        let answers =
            self.is_lifted_type_param(ty) && (test == NullishTest::Either || self.indexes_utf16());
        if !answers {
            return Ok(None);
        }
        let held = self.operand_borrow_expr(value)?;
        let carried = if test == NullishTest::Either {
            None
        } else {
            self.erasure_policy(*name)?
        };
        if let Some(policy) = carried {
            if ty != of {
                return Ok(None);
            }
            let is_null = format!("{policy}::is_null({})", held.borrowed_value().delimited());
            return Ok(Some(if test == NullishTest::Null {
                RustExpr::chain(is_null)
            } else {
                RustExpr::atom(format!(
                    "({}.smelt_is_nullish() && !{is_null})",
                    held.tight()
                ))
            }));
        }
        let asked = match test {
            NullishTest::Either => "smelt_is_nullish",
            NullishTest::Null => "smelt_is_null",
            NullishTest::Undefined => "smelt_is_undefined_tag",
        };
        Ok(Some(RustExpr::chain(format!("{}.{asked}()", held.tight()))))
    }

    /// Writes the test `absence` of `lhs` and `rhs`, or its negation.
    pub(super) fn write_parameter_absence(
        &self,
        absence: ParameterAbsence,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let bang = if negated { "!" } else { "" };
        Ok(RustExpr::atom(match absence {
            ParameterAbsence::Erased { value } => format!(
                "{bang}smelt_unknown_is_nullish({})",
                self.erase(value.of(lhs, rhs).0)?
                    .borrowed_value()
                    .delimited()
            ),
            ParameterAbsence::Generic { value, test } => {
                let asked = value.of(lhs, rhs).0;
                if let Some(answer) = self.absence_it_answers(asked, test)? {
                    return Ok(RustExpr::atom(format!("{bang}{}", answer.tight())));
                }
                let copy = self.erase(asked)?;
                self.carrier_format(
                    self.carrier()?,
                    format_args!("{bang}matches!({}, {})", copy.delimited(), test.pattern()),
                )
            }
            ParameterAbsence::InAnArm { value, test } => {
                let tested = value.of(lhs, rhs).0;
                let place = self.operand_borrow_expr(tested)?;
                let reference = RustExpr::atom(format!("&{}", place.tight()));
                let absent = self.absent_in_an_arm(&reference, self.operand_ty(tested)?, test)?;
                return Ok(if negated {
                    RustExpr::atom(format!("!({})", absent.delimited()))
                } else {
                    absent
                });
            }
        }))
    }

    /// Whether `dest` is a temporary that exists only to be the absent side
    /// of absence tests of lifted type parameter values
    /// ([`Self::lifted_param_absence_expr`]): typed as the lifted parameter,
    /// defined once by the absent constant, and read by nothing but equality
    /// tests.
    ///
    /// Such a temporary is never read by the emitted Rust (the test matches
    /// the erased copy against the absent tag), and a real `T` cannot hold
    /// the absent value: recovering one from `undefined` panics for a class
    /// instantiation. Its declaration is therefore filled from the `Default`
    /// bound instead ([`Self::absence_probe_placeholder`]).
    pub(super) fn is_absence_probe_temp(&self, dest: LocalId) -> Result<bool, EmitError> {
        let ty = self.local_decl(dest)?.ty;
        if !self.is_lifted_type_param(ty) {
            return Ok(false);
        }
        if !absent_only_locals(&self.function.locals, &self.function.blocks).contains_key(&dest) {
            return Ok(false);
        }
        for block in &self.function.blocks {
            for statement in &block.statements {
                if !statement.reads_local(dest) {
                    continue;
                }
                // Only a test `lifted_param_absence_expr` renders leaves the
                // temporary unread: an equality whose other side has an
                // erased copy.
                let Statement::Assign {
                    value: Rvalue::Binary { op, lhs, rhs },
                    ..
                } = statement
                else {
                    return Ok(false);
                };
                let reads_dest = |operand: &Operand| {
                    matches!(
                        operand,
                        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
                            if *local == dest
                    )
                };
                let other = if reads_dest(lhs) { rhs } else { lhs };
                if !is_equality(*op)
                    || reads_dest(other)
                    || self.lifted_param_copy(other)?.is_none()
                {
                    return Ok(false);
                }
            }
            let mut read = false;
            if let Some(terminator) = &block.terminator {
                terminator.reads(|operand| operand.read_locals(&mut |local| read |= local == dest));
            }
            if read {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The value an absence-probe temporary ([`Self::is_absence_probe_temp`])
    /// is declared with: never read, so any `T` does.
    pub(super) fn absence_probe_placeholder() -> &'static str {
        "Default::default()"
    }
}
