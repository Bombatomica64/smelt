//! How an operator is applied, decided before anything is written.
//!
//! JavaScript's operators convert their operands by the values they hold, and
//! Rust's take two operands of one type. [`FunctionEmitter::operation`] reads
//! the types of the operands and says which of a few forms the operation has;
//! [`FunctionEmitter::write_operation`] writes it. The rules are asked in order,
//! and the first that knows the pair decides: a rule for a narrower pair stands
//! before a wider one.
//!
//! An [`Operation`] holds types and names the operands by [`Side`]. It holds no
//! Rust text. A part of an operand (an item, a present value) is compared by its
//! own rule when it is written, so a type that names itself needs no plan that
//! does.
//!
//! # Requirements
//!
//! Behavior: each operand is evaluated once, left before right, and the answer
//! is the one the language of the body gives for the values.
//!
//! Type preservation: an operand is erased only where its own type is, or where
//! the other operand's is and nothing but the running program can tell them
//! apart.

use smelt_hir::{BinOp, Type, TypeId};
use smelt_mir::Operand;

use super::FunctionEmitter;
use super::bigint::BigIntRule;
use super::fixed_int::FixedIntRule;
use super::py_int::PyIntRule;
use crate::EmitError;
use crate::rust::RustExpr;

mod addition;
mod arithmetic;
mod bits;
mod cast;
mod contents;
mod equality;
mod function_keys;
pub(super) mod identity;
mod loose;
mod number_test;
mod optional_pair;
mod truth;
mod unary;

pub(in crate::emitter) use addition::Concatenation;
pub(in crate::emitter) use arithmetic::Infix;
pub(in crate::emitter) use bits::BitsRule;
pub(in crate::emitter) use equality::{EqualityRule, NullishTest};
pub(in crate::emitter) use function_keys::FunctionKeyForm;

/// One of the two operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Side {
    /// The left one.
    Left,
    /// The right one.
    Right,
}

impl Side {
    /// Both, in the order a rule for either tries them.
    const BOTH: [Self; 2] = [Self::Left, Self::Right];

    /// `own`, the value of this side, and `other`, in the order left and right;
    /// or, for a left and a right value, the one on this side first.
    pub(in crate::emitter) fn pair<T>(self, own: T, other: T) -> (T, T) {
        match self {
            Self::Left => (own, other),
            Self::Right => (other, own),
        }
    }

    /// The operand on this side, then the other.
    pub(in crate::emitter) const fn of<'operand>(
        self,
        lhs: &'operand Operand,
        rhs: &'operand Operand,
    ) -> (&'operand Operand, &'operand Operand) {
        match self {
            Self::Left => (lhs, rhs),
            Self::Right => (rhs, lhs),
        }
    }
}

/// How an operator is applied to two operands.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) enum Operation {
    /// An equality, or its negation.
    Equality(EqualityRule),
    /// An operation of which an operand is, or may be, a `bigint`.
    BigInt(BigIntRule),
    /// An operation of a Python `int`.
    PyInt(PyIntRule),
    /// An operation between integers of a proven width.
    FixedInt(FixedIntRule),
    /// `+` that adds or concatenates by what the operands hold at run time.
    DynamicAddition,
    /// Python `bytes + bytes` produces a new byte sequence.
    ByteConcatenation,
    /// `+` that concatenates.
    Concatenation(Concatenation),
    /// `<`, `<=`, `>` or `>=` of two erased values: two texts compare as
    /// texts, any other pair as numbers.
    ErasedOrdering,
    /// Rust's own operator between the operands, each read as the rule says.
    Infix(Infix),
    /// A bitwise operator or a shift.
    Bits(BitsRule),
}

impl FunctionEmitter<'_> {
    /// How `lhs op rhs` is computed for a destination of type `dest_ty`.
    ///
    /// # Errors
    /// An operand of a type the program does not have.
    pub(in crate::emitter) fn operation(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Operation, EmitError> {
        if op.is_equality() {
            return self.equality_operation(op, lhs, rhs, dest_ty);
        }
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        if op == BinOp::Add
            && left == right
            && self.py_stdlib_class_of(left) == Some(smelt_stdlib::StdlibClass::PyBytes)
        {
            return Ok(Operation::ByteConcatenation);
        }
        if self.adds_by_value(op, left, right, dest_ty) {
            return Ok(Operation::DynamicAddition);
        }
        if let Some(rule) = self.integer_operation(op, lhs, rhs)? {
            return Ok(rule);
        }
        if let Some(infix) = self.optional_operands_infix(op, left, right, dest_ty)? {
            return Ok(Operation::Infix(infix));
        }
        if let Some(concatenation) = self.concatenation(op, left, right, dest_ty) {
            return Ok(Operation::Concatenation(concatenation));
        }
        if let Some(infix) = self.erased_arithmetic_infix(op, left, right, dest_ty)? {
            return Ok(Operation::Infix(infix));
        }
        if op.is_ordering()
            && let Some(ordering) = self.ordering_operation(left, right)?
        {
            return Ok(ordering);
        }
        if let Some(infix) = self.numeric_comparison_infix(op, left, right, dest_ty)? {
            return Ok(Operation::Infix(infix));
        }
        if let Some(infix) = self.typed_infix(op, dest_ty) {
            return Ok(Operation::Infix(infix));
        }
        Ok(match self.bits_rule(op, left, right, dest_ty) {
            Some(rule) => Operation::Bits(rule),
            None => Operation::Infix(Infix::OWN),
        })
    }

    /// The rule of an operation between integers that are no JavaScript number:
    /// a `bigint`, a Python `int`.
    fn integer_operation(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<Operation>, EmitError> {
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        if let Some(rule) = self.bigint_rule(op, left, right) {
            return Ok(Some(Operation::BigInt(rule)));
        }
        if let Some(rule) = self.py_int_rule(op, left, right) {
            return Ok(Some(Operation::PyInt(rule)));
        }
        Ok(if op.is_equality() {
            None
        } else {
            self.fixed_int_rule(op, lhs, rhs)?.map(Operation::FixedInt)
        })
    }

    /// `lhs op rhs`, for a destination of type `dest_ty`.
    ///
    /// # Errors
    /// As [`Self::operation`], and where an operand has no Rust form.
    pub(in crate::emitter) fn binary_expr(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let operation = self.operation(op, lhs, rhs, dest_ty)?;
        self.write_operation(&operation, op, (lhs, rhs), dest_ty)
    }

    /// Writes `operation` of `lhs op rhs`.
    fn write_operation(
        &self,
        operation: &Operation,
        op: BinOp,
        (lhs, rhs): (&Operand, &Operand),
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match operation {
            Operation::Equality(rule) => self.write_equality(rule, op, (lhs, rhs), dest_ty),
            Operation::BigInt(rule) => self.write_bigint_operation(*rule, op, (lhs, rhs), dest_ty),
            Operation::PyInt(rule) => self.write_py_int_operation(*rule, op, (lhs, rhs), dest_ty),
            Operation::FixedInt(rule) => self.write_fixed_int_operation(*rule, op, lhs, rhs),
            Operation::ByteConcatenation => {
                let left = self.operand_borrow_expr(lhs)?;
                let right = self.operand_borrow_expr(rhs)?;
                Ok(RustExpr::atom(format!(
                    "[{}.as_slice(), {}.as_slice()].concat()",
                    left.tight(),
                    right.tight()
                )))
            }
            Operation::DynamicAddition => self.write_dynamic_addition(lhs, rhs),
            Operation::Concatenation(concatenation) => {
                self.write_concatenation(*concatenation, lhs, rhs, dest_ty)
            }
            Operation::ErasedOrdering => self.write_erased_ordering(op, lhs, rhs),
            Operation::Infix(infix) => self.write_infix(*infix, op, lhs, rhs),
            Operation::Bits(rule) => self.write_bits(*rule, op, (lhs, rhs), dest_ty),
        }
    }

    /// The type of the present value of `Option<T>`; `None` for any other type.
    fn optional_inner_ty(&self, ty: TypeId) -> Option<TypeId> {
        match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => Some(*inner),
            _ => None,
        }
    }

    /// Whether `ty` is a Rust number: `i64` or `f64`.
    pub(super) fn is_numeric_type(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Int | Type::Float))
    }

    /// Whether `ty` is a string, of either language.
    fn is_text_type(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::String | Type::PyStr))
    }

    /// How each operator, cast and test of this function is applied,
    /// in the order of its statements, for the unit tests.
    #[cfg(test)]
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only these statements apply an operator"
    )]
    pub(crate) fn operator_decisions(
        &self,
        function: &smelt_mir::MirFunction,
    ) -> Result<Vec<String>, EmitError> {
        let mut found = Vec::new();
        for block in &function.blocks {
            for statement in &block.statements {
                let smelt_mir::Statement::Assign { dest, value } = statement else {
                    continue;
                };
                let dest_ty = self.place_ty(&smelt_mir::Place::Local(*dest))?;
                found.push(match value {
                    smelt_mir::Rvalue::Binary { op, lhs, rhs } => {
                        format!("{:?}", self.operation(*op, lhs, rhs, dest_ty)?)
                    }
                    smelt_mir::Rvalue::Unary { op, operand } => {
                        format!(
                            "{:?}",
                            self.unary_rule(*op, self.operand_ty(operand)?, dest_ty)
                        )
                    }
                    smelt_mir::Rvalue::PrimitiveCast { op, operand } => {
                        match self.cast(*op, operand, dest_ty)? {
                            cast::Cast::Truth => {
                                format!("Truth({:?})", self.truth(self.operand_ty(operand)?)?)
                            }
                            other => format!("{other:?}"),
                        }
                    }
                    smelt_mir::Rvalue::NumericPredicate { operand, .. } => {
                        format!("{:?}", self.number_test(operand)?)
                    }
                    _ => continue,
                });
            }
        }
        Ok(found)
    }
}
