//! The MIR-to-rows translation: which locals are variables, what each
//! statement does to the facts, and which rows a branch adds.
//!
//! This module is part of the trusted base (with the certificate checker): a
//! row it emits must hold of every run of the generated program.
//!
//! # Variables
//!
//! * every `FixedInt` local. `IntegerRange` only retypes a local after proving
//!   every value it takes is an integer in `[-2^53, 2^53]`, so the generated
//!   Rust holds it in a machine integer and `+`, `-` and comparisons on it are
//!   exact integer operations;
//! * one length variable `L_xs` per list-typed local `xs`: the `Vec` length of
//!   the buffer `xs` names right now.
//!
//! # Statements (whitelist)
//!
//! A statement is *neutral* when it can neither run source code nor change any
//! list's length: a copy, a constant, `+ - * / % < ...` and unary operators on
//! primitive operands, `len`, a primitive cast, a fresh list literal, an element
//! read of a list. Anything else is *opaque*. An opaque statement forgets
//! (projects out) the length of every list that is not *confined* and of every
//! list it mentions. A confined list (`list_escape`: one local names its buffer
//! for its whole lifetime and no handle leaves the frame) can only change
//! length through a statement that names it, so an opaque statement that does
//! not name it cannot reach it. Calls, awaits and the unknown-variant default
//! fall in "opaque"; a newly added `Rvalue` variant is opaque until listed.
//!
//! Integer definitions: `x = c`, `x = y`, `x = a ± b`, `x = len xs` become the
//! equality `x = expr` after projecting the old `x` out (through a scratch
//! column when `expr` reads `x`); any other definition of a variable projects
//! it out.
//!
//! # Branches
//!
//! A `switch` on a comparison of two integer operands (variables or integral
//! constants) adds the comparison on the `then` edge and its negation on the
//! `else` edge. `a < b` becomes `a - b <= -1`: both sides are integers, so the
//! strict inequality and the shifted one agree. `!=` adds nothing (a
//! disjunction). Unproven `number` operands never produce a row.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, IntWidth, Type, TypeInterner, UnaryOp};

use super::oracle::Axioms;
use super::rows::{Facts, Row, Var};
use crate::{
    BasicBlock, Constant, LocalDecl, LocalId, Operand, Place, Rvalue, Statement, Terminator,
};

/// Largest length a JavaScript array (and, in practice, any `Vec` a program
/// builds) can have.
const MAX_LENGTH: i64 = (1 << 32) - 1;

/// Largest magnitude of an integer constant used in a row.
const EXACT_LIMIT: i64 = 1 << 53;

/// Maps the tracked locals of one body to LP columns.
pub(super) struct Vars {
    /// `FixedInt` locals.
    ints: HashMap<LocalId, Var>,
    /// List locals, to their length variable.
    lens: HashMap<LocalId, Var>,
    /// Lists no statement can resize without naming them.
    confined: HashSet<LocalId>,
    /// The scratch column used by self-referencing definitions.
    scratch: Var,
    /// Per-local flags: whether its declared type is a primitive that no
    /// operator can run source code on.
    primitive: Vec<bool>,
    /// List locals whose element type is such a primitive.
    primitive_elements: HashSet<LocalId>,
}

/// An affine form `sum coeffs + constant`.
type Affine = (Vec<(Var, i64)>, i64);

impl Vars {
    /// The variables of a body, with their type axioms.
    pub(super) fn new(
        locals: &[LocalDecl],
        types: &TypeInterner,
        confined: HashSet<LocalId>,
        axioms: &mut Axioms,
    ) -> Self {
        let mut ints = HashMap::new();
        let mut lens = HashMap::new();
        let mut next: Var = 0;
        let mut primitive = Vec::with_capacity(locals.len());
        let mut primitive_elements = HashSet::new();
        let is_primitive = |ty: Option<&Type>| {
            matches!(
                ty,
                Some(
                    Type::Float
                        | Type::Int
                        | Type::FixedInt(_)
                        | Type::Bool
                        | Type::String
                        | Type::BigInt
                )
            )
        };
        for (index, decl) in locals.iter().enumerate() {
            let Ok(raw) = u32::try_from(index) else { break };
            let local = LocalId(raw);
            let ty = types.get(decl.ty);
            primitive.push(is_primitive(ty));
            if let Some(Type::List(item)) = ty
                && is_primitive(types.get(*item))
            {
                primitive_elements.insert(local);
            }
            match ty {
                Some(Type::FixedInt(width)) => {
                    if *width == IntWidth::Usize
                        && let Some(row) = Row::new([(next, -1)], 0)
                    {
                        axioms.add(next, row);
                    }
                    ints.insert(local, next);
                    next += 1;
                }
                Some(Type::List(_)) => {
                    if let (Some(low), Some(high)) =
                        (Row::new([(next, -1)], 0), Row::new([(next, 1)], MAX_LENGTH))
                    {
                        axioms.add(next, low);
                        axioms.add(next, high);
                    }
                    lens.insert(local, next);
                    next += 1;
                }
                _ => {}
            }
        }
        Self {
            ints,
            lens,
            confined,
            scratch: next,
            primitive,
            primitive_elements,
        }
    }

    /// Whether the body has anything to reason about.
    pub(super) fn is_empty(&self) -> bool {
        self.ints.is_empty() || self.lens.is_empty()
    }

    /// The variable of a `FixedInt` local.
    pub(super) fn int(&self, local: LocalId) -> Option<Var> {
        self.ints.get(&local).copied()
    }

    /// The length variable of a list local.
    pub(super) fn len(&self, local: LocalId) -> Option<Var> {
        self.lens.get(&local).copied()
    }

    /// Whether `operand` reads a value no operator can run source code on.
    fn is_primitive(&self, operand: &Operand) -> bool {
        match operand {
            Operand::Const(_) => true,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                self.primitive.get(local.0 as usize).copied().unwrap_or(false)
            }
            // An element of a list of primitives: a `Vec` read, then a primitive.
            Operand::Copy(Place::Index { base, .. }) | Operand::Move(Place::Index { base, .. }) => {
                self.primitive_elements.contains(base)
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        }
    }

    /// The affine form of an integer operand: a variable or an integral constant.
    fn operand_affine(&self, operand: &Operand) -> Option<Affine> {
        match operand {
            Operand::Const(constant) => integral_constant(constant).map(|value| (Vec::new(), value)),
            _ => operand.local().and_then(|local| self.int(local)).map(|var| (vec![(var, 1)], 0)),
        }
    }

    /// The affine form of an integer definition, if it is one of the forms.
    fn rvalue_affine(&self, value: &Rvalue) -> Option<Affine> {
        match value {
            Rvalue::Use(operand) => self.operand_affine(operand),
            Rvalue::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } => {
                let (mut coeffs, left) = self.operand_affine(lhs)?;
                let (right_coeffs, right) = self.operand_affine(rhs)?;
                let sign = if *op == BinOp::Add { 1 } else { -1 };
                coeffs.extend(right_coeffs.into_iter().map(|(var, coeff)| (var, coeff * sign)));
                Some((coeffs, left.checked_add(right.checked_mul(sign)?)?))
            }
            Rvalue::Len {
                operand: Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base)),
            } => self.len(*base).map(|var| (vec![(var, 1)], 0)),
            _ => None,
        }
    }

    /// Whether evaluating `value` can neither run source code nor resize a list.
    fn is_neutral(&self, value: &Rvalue) -> bool {
        match value {
            Rvalue::Use(operand) => self.is_neutral_read(operand),
            Rvalue::Binary { lhs, rhs, .. } => self.is_primitive(lhs) && self.is_primitive(rhs),
            Rvalue::Unary { operand, .. } | Rvalue::PrimitiveCast { operand, .. } => {
                self.is_primitive(operand)
            }
            // The `Vec` or string length; no getter runs.
            Rvalue::Len { operand } => operand
                .local()
                .is_some_and(|local| self.lens.contains_key(&local) || self.is_primitive(operand)),
            // A fresh buffer: storing elements resizes nothing that exists.
            Rvalue::List(items) => items.iter().all(|item| self.is_neutral_read(item)),
            _ => false,
        }
    }

    /// Whether reading `operand` is plain: a local, a constant, or an element
    /// of a list (a `Vec` read, which runs no getter).
    fn is_neutral_read(&self, operand: &Operand) -> bool {
        match operand.place() {
            None | Some(Place::Local(_)) => true,
            Some(Place::Index { base, .. }) => self.lens.contains_key(base),
            Some(Place::Field { .. } | Place::Global { .. }) => false,
        }
    }

    /// Projects out the length of every list an opaque step may resize:
    /// every non-confined list and every list in `mentioned`.
    fn forget_lengths(&self, facts: &mut Facts, mentioned: &HashSet<LocalId>) -> bool {
        let mut lens: Vec<(LocalId, Var)> = self
            .lens
            .iter()
            .filter(|(local, _)| !self.confined.contains(local) || mentioned.contains(local))
            .map(|(local, var)| (*local, *var))
            .collect();
        lens.sort_unstable_by_key(|(local, _)| local.0);
        lens.into_iter().all(|(_, var)| facts.eliminate(var))
    }

    /// Defines tracked `dest` as `value`. Returns `false` when the facts
    /// become contradictory (the point is unreachable).
    fn define(&self, facts: &mut Facts, dest: LocalId, value: &Rvalue) -> bool {
        if let Some(var) = self.int(dest) {
            return match self.rvalue_affine(value) {
                Some((coeffs, constant)) => self.assign(facts, var, &coeffs, constant),
                None => facts.eliminate(var),
            };
        }
        if let Some(var) = self.len(dest) {
            let known = match value {
                Rvalue::List(items) => i64::try_from(items.len()).ok().map(|n| (Vec::new(), n)),
                Rvalue::Use(operand) => operand
                    .local()
                    .and_then(|source| self.len(source))
                    .map(|source| (vec![(source, 1)], 0)),
                _ => None,
            };
            return match known {
                Some((coeffs, constant)) => self.assign(facts, var, &coeffs, constant),
                None => facts.eliminate(var),
            };
        }
        true
    }

    /// `var := sum coeffs + constant`, exact even when the form reads `var`.
    fn assign(&self, facts: &mut Facts, var: Var, coeffs: &[(Var, i64)], constant: i64) -> bool {
        let reads_self = coeffs.iter().any(|(read, _)| *read == var);
        let target = if reads_self { self.scratch } else { var };
        if reads_self {
            // The scratch column is never live between statements.
            if !facts.eliminate(self.scratch) {
                return false;
            }
        } else if !facts.eliminate(var) {
            return false;
        }
        // target - (coeffs + constant) = 0
        let mut difference: Vec<(Var, i64)> = vec![(target, 1)];
        difference.extend(coeffs.iter().map(|(read, coeff)| (*read, -coeff)));
        let Some(negated) = constant.checked_neg() else {
            return facts.eliminate(target);
        };
        if !facts.add_equality(&difference, negated) {
            return false;
        }
        if reads_self {
            if !facts.eliminate(var) {
                return false;
            }
            facts.rename(self.scratch, var);
        }
        true
    }

    /// Applies one statement. Returns `false` when the point after it is unreachable.
    pub(super) fn apply(&self, statement: &Statement, facts: &mut Facts) -> bool {
        let (dest, value) = match statement {
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => (Some(*dest), value),
            Statement::AssignPlace { value, .. } => (None, value),
            Statement::DictEntryUpdate { current, .. } => {
                return self.forget_lengths(facts, &mentioned_locals(statement))
                    && self.forget_local(facts, *current);
            }
            Statement::StorageLive(_) => return true,
        };
        let neutral = dest.is_some() && self.is_neutral(value);
        if !neutral && !self.forget_lengths(facts, &mentioned_locals(statement)) {
            return false;
        }
        match dest {
            Some(dest) => self.define(facts, dest, value),
            None => true,
        }
    }

    /// Applies a terminator's own effect (before its edges are taken): an
    /// opaque call or await, and the definition of its destination.
    pub(super) fn apply_terminator(&self, terminator: &Terminator, facts: &mut Facts) -> bool {
        match terminator {
            Terminator::Call { dest, unwind, .. } | Terminator::Await { dest, unwind, .. } => {
                let mut mentioned = HashSet::new();
                terminator.reads(|operand| operand.read_locals(&mut |local| {
                    mentioned.insert(local);
                }));
                if let Terminator::Call {
                    callee: crate::Callee::Op(op, _),
                    ..
                } = terminator
                {
                    op.read_locals(|local| {
                        mentioned.insert(local);
                    });
                }
                self.forget_lengths(facts, &mentioned)
                    && self.forget_local(facts, *dest)
                    && unwind
                        .and_then(|handler| handler.exception_local)
                        .is_none_or(|local| self.forget_local(facts, local))
            }
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => true,
        }
    }

    /// Projects out whatever variable `local` carries.
    fn forget_local(&self, facts: &mut Facts, local: LocalId) -> bool {
        let int = self.int(local).is_none_or(|var| facts.eliminate(var));
        int && self.len(local).is_none_or(|var| facts.eliminate(var))
    }

    /// The rows a `switch` adds on its `then` (`sense = true`) or `else` edge.
    ///
    /// The condition must be defined in `block` by a comparison (through any
    /// number of `!`) of two integer operands that nothing after the
    /// comparison in the block redefines; otherwise no row.
    pub(super) fn guard_rows(&self, block: &BasicBlock, cond: &Operand, sense: bool) -> Vec<Row> {
        let Some((op, lhs, rhs)) = self.guard(block, cond) else {
            return Vec::new();
        };
        let op = if sense { op } else { op.negated().unwrap_or(op) };
        let (Some((left, l0)), Some((right, r0))) = (self.operand_affine(&lhs), self.operand_affine(&rhs))
        else {
            return Vec::new();
        };
        // lhs - rhs as coefficients, constant moved to the bound.
        let mut difference = left.clone();
        difference.extend(right.iter().map(|(var, coeff)| (*var, -coeff)));
        let negated_difference: Vec<(Var, i64)> =
            difference.iter().map(|(var, coeff)| (*var, -coeff)).collect();
        let Some(offset) = r0.checked_sub(l0) else {
            return Vec::new();
        };
        // lhs - rhs <= k  <=>  sum(difference) <= k + r0 - l0.
        let at_most = |k: i64| offset.checked_add(k).and_then(|bound| Row::new(difference.iter().copied(), bound));
        let at_least = |k: i64| {
            // lhs - rhs >= k  <=>  -(sum difference) <= -(k + r0 - l0)
            offset
                .checked_add(k)
                .and_then(i64::checked_neg)
                .and_then(|bound| Row::new(negated_difference.iter().copied(), bound))
        };
        let rows = match op {
            BinOp::Lt => vec![at_most(-1)],
            BinOp::Lte => vec![at_most(0)],
            BinOp::Gt => vec![at_least(1)],
            BinOp::Gte => vec![at_least(0)],
            BinOp::Eq | BinOp::StrictEq | BinOp::JsStrictEq | BinOp::JsLooseEq => {
                vec![at_most(0), at_least(0)]
            }
            _ => Vec::new(),
        };
        rows.into_iter().flatten().collect()
    }

    /// The comparison a `switch` condition tests, normalized so `true` means `lhs op rhs`.
    fn guard(&self, block: &BasicBlock, cond: &Operand) -> Option<(BinOp, Operand, Operand)> {
        let statements = &block.statements;
        let mut target = cond.local()?;
        let mut negated = false;
        let mut cursor = statements.len();
        loop {
            let (position, value) = statements[..cursor]
                .iter()
                .enumerate()
                .rev()
                .find_map(|(position, statement)| match statement {
                    Statement::Assign { dest, value }
                    | Statement::AssignPlace {
                        place: Place::Local(dest),
                        value,
                    } if *dest == target => Some((position, value)),
                    _ => None,
                })?;
            match value {
                Rvalue::Unary {
                    op: UnaryOp::Not,
                    operand,
                } => {
                    target = operand.local()?;
                    negated = !negated;
                    cursor = position;
                }
                Rvalue::Binary { op, lhs, rhs } if op.is_comparison() => {
                    self.operand_affine(lhs)?;
                    self.operand_affine(rhs)?;
                    let compared: Vec<LocalId> =
                        [lhs, rhs].into_iter().filter_map(Operand::local).collect();
                    let redefined = statements[position + 1..]
                        .iter()
                        .any(|statement| statement.defs().is_some_and(|dest| compared.contains(&dest)));
                    if redefined {
                        return None;
                    }
                    let op = if negated { op.negated()? } else { *op };
                    return Some((op, lhs.clone(), rhs.clone()));
                }
                _ => return None,
            }
        }
    }
}

/// Every local a statement reads or writes, through any projection.
fn mentioned_locals(statement: &Statement) -> HashSet<LocalId> {
    let mut mentioned = HashSet::new();
    statement.read_locals(|local| {
        mentioned.insert(local);
    });
    if let Some(dest) = statement.defs() {
        mentioned.insert(dest);
    }
    mentioned
}

/// An integral constant within `2^53`, if `constant` is one.
fn integral_constant(constant: &Constant) -> Option<i64> {
    match constant {
        Constant::Int(value) if value.abs() <= EXACT_LIMIT => Some(*value),
        Constant::Float(value)
            if value.is_finite()
                && value.fract() == 0.0
                && !(*value == 0.0 && value.is_sign_negative())
                && value.abs() <= 9_007_199_254_740_992.0 =>
        {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "value is integral and within 2^53, so it converts exactly"
            )]
            Some(*value as i64)
        }
        _ => None,
    }
}
