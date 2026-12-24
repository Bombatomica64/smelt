//! The MIR-to-facts translation: which locals are variables, what each
//! statement does to the facts, and which facts a branch adds.
//!
//! This module is trusted: a fact it states must hold of every run of the
//! generated program.
//!
//! # Variables
//!
//! * every `FixedInt` local. `IntegerRange` only retypes a local after proving
//!   every value it takes is an integer in `[-2^53, 2^53]`, so the generated
//!   Rust holds it in a machine integer and `+`, `-` and comparisons on it are
//!   exact integer operations;
//! * one length per list-typed local `xs`: the `Vec` length of the buffer `xs`
//!   names right now.
//!
//! Lengths and `usize` locals are never negative.
//!
//! Variables that never meet in a definition, a comparison or a read have
//! nothing to say about each other, so each connected *group* has its own small
//! [`Zone`], and a group without a list read has none.
//!
//! # Statements (whitelist)
//!
//! A statement is *neutral* when it can neither run source code nor change any
//! list's length: a copy, a constant, `+ - * / % < ...` and unary operators on
//! primitive operands, `len`, a primitive cast, a fresh list literal, an element
//! read of a list. Anything else is *opaque*, a store into a list (a write past
//! the end grows it) and `xs.length = n` included. An opaque statement forgets
//! the length of every list that is not *confined* and of every list it
//! mentions. A confined list (`list_escape`: one local names its buffer
//! for its whole lifetime and no handle leaves the frame) can only change
//! length through a statement that names it, so an opaque statement that does
//! not name it cannot reach it. Calls, awaits and the unknown-variant default
//! fall in "opaque"; a newly added `Rvalue` variant is opaque until listed.
//!
//! Integer definitions: `x = c`, `x = y`, `x = a ± b` and `x = len xs` say what
//! `x` is; any other definition of a variable forgets it.
//!
//! # Branches
//!
//! A `switch` on a comparison of two integer operands (variables or integral
//! constants) adds the comparison on the `then` edge and its negation on the
//! `else` edge. `a < b` becomes `a - b <= -1`: both sides are integers, so the
//! strict inequality and the shifted one agree. `!=` adds nothing. Unproven
//! `number` operands never produce a fact.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, IntWidth, Type, TypeInterner, UnaryOp};

use super::Reach;
use super::zone::{Bound, Fact, Reached, Var, ZERO, Zone, fact, plus};
use crate::{
    BasicBlock, Constant, LocalDecl, LocalId, Operand, Place, Rvalue, Statement, Terminator,
};

/// Largest magnitude of an integer constant used in a fact.
const EXACT_LIMIT: i64 = 1 << 53;

/// What is known at a program point: one [`Zone`] per group of variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Facts {
    /// The zones, by group.
    zones: Vec<Zone>,
}

impl Facts {
    /// What holds in every state of either.
    pub(super) fn merge(&self, other: &Self) -> Self {
        self.pairwise(other, Zone::merge)
    }

    /// `self` weakened until it holds in `next` too; see [`Zone::widen`].
    pub(super) fn widen(&self, next: &Self, thresholds: &[i64]) -> Self {
        self.pairwise(next, |old, new| old.widen(new, thresholds))
    }

    /// The same states with every zone closed, if there is one.
    pub(super) fn closed(&self) -> Option<Self> {
        let zones = self.zones.iter().map(Zone::closed).collect::<Option<_>>()?;
        Some(Self { zones })
    }

    /// `combine` on each group's two zones.
    fn pairwise(&self, other: &Self, combine: impl Fn(&Zone, &Zone) -> Zone) -> Self {
        let pairs = self.zones.iter().zip(&other.zones);
        Self {
            zones: pairs.map(|(left, right)| combine(left, right)).collect(),
        }
    }
}

/// Where the facts about one local are: a group and a variable of its zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Column {
    /// Index of the zone.
    group: usize,
    /// Variable in the zone.
    var: Var,
}

/// The tracked locals of one body.
pub(super) struct Vars {
    /// `FixedInt` locals (their value) and list locals (their length) of the
    /// groups that have a list read.
    columns: HashMap<LocalId, Column>,
    /// Per group: which variables are never negative.
    never_negative: Vec<Vec<bool>>,
    /// Every list local.
    lists: HashSet<LocalId>,
    /// Lists no statement can resize without naming them.
    confined: HashSet<LocalId>,
    /// Locals a closure shares with this body, so any call may write them.
    captured: HashSet<LocalId>,
    /// Per-local flags: whether its declared type is a primitive that no
    /// operator can run source code on.
    primitive: Vec<bool>,
    /// List locals whose element type is such a primitive.
    primitive_elements: HashSet<LocalId>,
}

/// `local + offset`, or `offset` alone: an operand of the integer forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Term {
    /// The integer local, or the list whose length it is.
    local: Option<LocalId>,
    /// The constant part.
    offset: i64,
}

/// An integer definition: `left + right` or `left - right`.
#[derive(Debug, Clone, Copy)]
struct Definition {
    /// First operand.
    left: Term,
    /// Second operand; the constant 0 in a copy.
    right: Term,
    /// Whether the second operand is subtracted.
    subtract: bool,
}

/// A guard's comparison: operator, left and right operand.
type Comparison = (BinOp, Operand, Operand);

/// The constant `offset`.
const fn constant_term(offset: i64) -> Term {
    Term {
        local: None,
        offset,
    }
}

impl Definition {
    /// `x = term`.
    const fn copy(left: Term) -> Self {
        Self {
            left,
            right: constant_term(0),
            subtract: false,
        }
    }
}

impl Vars {
    /// The variables of a body. `reach` holds the captures the body takes from
    /// the one that made it; those of the closures it makes are added here.
    pub(super) fn new(
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
        types: &TypeInterner,
        reach: Reach,
    ) -> Self {
        let Reach {
            confined,
            mut captured,
        } = reach;
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            if let Statement::Assign { value, .. }
            | Statement::AssignPlace { value, .. }
            | Statement::DictEntryUpdate { value, .. } = statement
                && let Rvalue::Closure { captures, .. } = value
            {
                captured.extend(captures.iter().filter_map(Operand::local));
            }
        }
        let mut vars = Self {
            columns: HashMap::new(),
            never_negative: Vec::new(),
            lists: HashSet::new(),
            confined,
            captured,
            primitive: Vec::with_capacity(locals.len()),
            primitive_elements: HashSet::new(),
        };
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
        // Each tracked local, and whether it is never negative.
        let mut tracked: Vec<(LocalId, bool)> = Vec::new();
        for (index, decl) in locals.iter().enumerate() {
            let Ok(raw) = u32::try_from(index) else { break };
            let local = LocalId(raw);
            let ty = types.get(decl.ty);
            vars.primitive.push(is_primitive(ty));
            match ty {
                Some(Type::FixedInt(width)) => tracked.push((local, *width == IntWidth::Usize)),
                Some(Type::List(item)) => {
                    tracked.push((local, true));
                    vars.lists.insert(local);
                    if is_primitive(types.get(*item)) {
                        vars.primitive_elements.insert(local);
                    }
                }
                _ => {}
            }
        }
        // While the groups are made, every tracked local is in `columns`, for
        // `term` to know it.
        for (local, _) in &tracked {
            vars.columns.insert(
                *local,
                Column {
                    group: 0,
                    var: ZERO,
                },
            );
        }
        let mut groups = Groups::default();
        for block in blocks {
            vars.connect(block, &mut groups);
        }
        vars.columns.clear();
        let mut numbers: HashMap<LocalId, usize> = HashMap::new();
        let read: HashSet<LocalId> = groups.read.iter().map(|list| groups.root(*list)).collect();
        for (local, never_negative) in tracked {
            let root = groups.root(local);
            if !read.contains(&root) {
                continue;
            }
            let next = numbers.len();
            let group = *numbers.entry(root).or_insert(next);
            if group == next {
                // `ZERO` is a variable of every zone.
                vars.never_negative.push(vec![true]);
            }
            if let Some(flags) = vars.never_negative.get_mut(group) {
                let var = flags.len();
                flags.push(never_negative);
                vars.columns.insert(local, Column { group, var });
            }
        }
        vars
    }

    /// Records which locals of `block` meet, and which lists it reads.
    fn connect(&self, block: &BasicBlock, groups: &mut Groups) {
        let mut site = |operand: &Operand| {
            let mut read = operand;
            while let Some(Place::Index { base, index, .. }) = read.place() {
                if let Some(at) = self.index_local(*base, index) {
                    groups.join(*base, at);
                    groups.read.push(*base);
                }
                read = index;
            }
        };
        for statement in &block.statements {
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                statement
            {
                value.reads(&mut site);
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(&mut site);
        }
        for statement in &block.statements {
            let (Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }) =
                statement
            else {
                continue;
            };
            if let Some(dest) = statement.defs()
                && self.columns.contains_key(&dest)
                && let Some(Definition { left, right, .. }) = self.definition(value)
            {
                for local in [left.local, right.local].into_iter().flatten() {
                    groups.join(dest, local);
                }
            }
            if let Rvalue::Binary { op, lhs, rhs } = value
                && op.is_comparison()
                && let (Some(left), Some(right)) = (self.term(lhs), self.term(rhs))
                && let (Some(one), Some(other)) = (left.local, right.local)
            {
                groups.join(one, other);
            }
        }
    }

    /// Whether the body has anything to reason about.
    pub(super) const fn is_empty(&self) -> bool {
        self.never_negative.is_empty()
    }

    /// The facts true by type alone.
    pub(super) fn anything(&self) -> Facts {
        let zones = self
            .never_negative
            .iter()
            .map(|flags| {
                let mut zone = Zone::anything(flags.len());
                for (var, never_negative) in flags.iter().enumerate() {
                    if *never_negative {
                        // Lower bounds alone cannot contradict each other.
                        let _: Reached = zone.assume(fact(ZERO, var, Some(0)));
                    }
                }
                zone
            })
            .collect();
        Facts { zones }
    }

    /// The local of an integer index into a list, if both are tracked.
    fn index_local(&self, base: LocalId, index: &Operand) -> Option<LocalId> {
        let local = index.local()?;
        (self.lists.contains(&base)
            && self.columns.contains_key(&base)
            && self.columns.contains_key(&local)
            && !self.lists.contains(&local))
        .then_some(local)
    }

    /// Whether `facts` prove `0 <= index < len(base)`.
    pub(super) fn proves(&self, facts: &Facts, base: LocalId, index: &Operand) -> bool {
        let Some(local) = self.index_local(base, index) else {
            return false;
        };
        let (Some(at), Some(len)) = (self.columns.get(&local), self.columns.get(&base)) else {
            return false;
        };
        facts
            .zones
            .get(at.group)
            .is_some_and(|zone| zone.in_bounds(at.var, len.var))
    }

    /// Whether `operand` reads a value no operator can run source code on.
    fn is_primitive(&self, operand: &Operand) -> bool {
        match operand {
            Operand::Const(_) => true,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                usize::try_from(local.0)
                    .ok()
                    .and_then(|at| self.primitive.get(at))
                    .copied()
                    .unwrap_or(false)
            }
            // An element of a list of primitives: a `Vec` read, then a primitive.
            Operand::Copy(Place::Index { base, .. }) | Operand::Move(Place::Index { base, .. }) => {
                self.primitive_elements.contains(base)
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        }
    }

    /// The integer an operand holds: a variable or an integral constant.
    fn term(&self, operand: &Operand) -> Option<Term> {
        match operand {
            Operand::Const(constant) => integral_constant(constant).map(constant_term),
            Operand::Copy(_) | Operand::Move(_) => operand
                .local()
                .and_then(|local| self.local_term(local, false)),
        }
    }

    /// The value of an integer local, or with `list` the length of a list local.
    fn local_term(&self, local: LocalId, list: bool) -> Option<Term> {
        (self.columns.contains_key(&local) && self.lists.contains(&local) == list).then_some(Term {
            local: Some(local),
            offset: 0,
        })
    }

    /// What `value` makes of an integer local, or of a list local's length: a
    /// literal's item count, or the length of the list a copy aliases.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the listed forms say what they are; any other or future Rvalue is unknown"
    )]
    fn definition(&self, value: &Rvalue) -> Option<Definition> {
        match value {
            Rvalue::Use(operand) => self
                .term(operand)
                .or_else(|| self.local_term(operand.local()?, true))
                .map(Definition::copy),
            Rvalue::Len {
                operand: Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base)),
            } => self.local_term(*base, true).map(Definition::copy),
            Rvalue::List(items) => i64::try_from(items.len())
                .ok()
                .map(|count| Definition::copy(constant_term(count))),
            Rvalue::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } => Some(Definition {
                left: self.term(lhs)?,
                right: self.term(rhs)?,
                subtract: *op == BinOp::Sub,
            }),
            _ => None,
        }
    }

    /// Whether evaluating `value` can neither run source code nor resize a list.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a whitelist: every Rvalue not listed, a future variant included, is opaque, the safe answer"
    )]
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
                .is_some_and(|local| self.lists.contains(&local) || self.is_primitive(operand)),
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
            Some(Place::Index { base, .. }) => self.lists.contains(base),
            Some(Place::Field { .. } | Place::Global { .. }) => false,
        }
    }

    /// Forgets the length of every list an opaque step may resize: every
    /// non-confined list and every list in `mentioned`.
    fn forget_lengths(&self, facts: &mut Facts, mentioned: &HashSet<LocalId>) -> Reached {
        self.lists
            .iter()
            .filter(|list| !self.confined.contains(list) || mentioned.contains(list))
            .try_for_each(|list| self.forget_local(facts, *list))
    }

    /// Forgets the value of an integer local or the length of a list local.
    fn forget_local(&self, facts: &mut Facts, local: LocalId) -> Reached {
        self.update(facts, local, |zone, var| {
            zone.forget(var);
            Ok(())
        })
    }

    /// Changes what is known about `local` with `change`, then adds back what
    /// its type says.
    fn update(
        &self,
        facts: &mut Facts,
        local: LocalId,
        change: impl FnOnce(&mut Zone, Var) -> Reached,
    ) -> Reached {
        let Some(Column { group, var }) = self.columns.get(&local).copied() else {
            return Ok(());
        };
        let Some(zone) = facts.zones.get_mut(group) else {
            return Ok(());
        };
        change(zone, var)?;
        let never_negative = self
            .never_negative
            .get(group)
            .and_then(|flags| flags.get(var));
        if never_negative == Some(&true) {
            zone.assume(fact(ZERO, var, Some(0)))?;
        }
        Ok(())
    }

    /// The variable of a term's local in its group's zone.
    fn var(&self, term: Term) -> Var {
        term.local
            .and_then(|local| self.columns.get(&local))
            .map_or(ZERO, |column| column.var)
    }

    /// Defines tracked `dest` as `value`.
    fn define(&self, facts: &mut Facts, dest: LocalId, value: &Rvalue) -> Reached {
        let Some(definition) = self.definition(value) else {
            return self.forget_local(facts, dest);
        };
        self.update(facts, dest, |zone, var| self.set(zone, var, definition))
    }

    /// `var = left ± right` in `zone` (the model's `sum` and `difference`).
    ///
    /// A sum of two variables is not a difference bound. What the bounds of each
    /// operand say about `var` and the other one is.
    fn set(&self, zone: &mut Zone, var: Var, definition: Definition) -> Reached {
        let Definition {
            mut left,
            mut right,
            subtract,
        } = definition;
        if !subtract && self.var(right) == var {
            std::mem::swap(&mut left, &mut right);
        }
        let (first, second) = (self.var(left), self.var(right));
        let (Some(minus_left), Some(minus_right)) =
            (left.offset.checked_neg(), right.offset.checked_neg())
        else {
            zone.forget(var);
            return Ok(());
        };
        // `right <= most` and `-right <= least`; the same for `left`.
        let most = plus(zone.bound(second, ZERO), Some(right.offset));
        let least = plus(zone.bound(ZERO, second), Some(minus_right));
        if subtract {
            let above = plus(
                zone.bound(first, second),
                left.offset.checked_add(minus_right),
            );
            let below = plus(
                zone.bound(second, first),
                right.offset.checked_add(minus_left),
            );
            zone.assign(
                var,
                first,
                plus(least, Some(left.offset)),
                plus(most, Some(minus_left)),
            )?;
            zone.assume(fact(var, ZERO, above))?;
            return zone.assume(fact(ZERO, var, below));
        }
        let left_most = plus(zone.bound(first, ZERO), Some(left.offset));
        let left_least = plus(zone.bound(ZERO, first), Some(minus_left));
        zone.assign(
            var,
            first,
            plus(most, Some(left.offset)),
            plus(least, Some(minus_left)),
        )?;
        if second == var {
            return Ok(());
        }
        zone.assume(fact(var, second, plus(left_most, Some(right.offset))))?;
        zone.assume(fact(second, var, plus(left_least, Some(minus_right))))
    }

    /// Applies one statement.
    pub(super) fn apply(&self, statement: &Statement, facts: &mut Facts) -> Reached {
        let (dest, value) = match statement {
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => (Some(*dest), value),
            Statement::AssignPlace { value, .. } => (None, value),
            Statement::DictEntryUpdate { current, .. } => {
                self.forget_lengths(facts, &mentioned_locals(statement))?;
                return self.forget_local(facts, *current);
            }
            Statement::StorageLive(_) => return Ok(()),
        };
        if dest.is_none() || !self.is_neutral(value) {
            self.forget_lengths(facts, &mentioned_locals(statement))?;
        }
        dest.map_or(Ok(()), |defined| self.define(facts, defined, value))
    }

    /// Applies a terminator's own effect (before its edges are taken): an
    /// opaque call or await, and the definition of its destination.
    pub(super) fn apply_terminator(&self, terminator: &Terminator, facts: &mut Facts) -> Reached {
        match terminator {
            Terminator::Call { dest, unwind, .. } | Terminator::Await { dest, unwind, .. } => {
                let mut mentioned = HashSet::new();
                terminator.reads(|operand| {
                    operand.read_locals(&mut |local| {
                        mentioned.insert(local);
                    });
                });
                if let Terminator::Call {
                    callee: crate::Callee::Op(op, _),
                    ..
                } = terminator
                {
                    op.read_locals(|local| {
                        mentioned.insert(local);
                    });
                }
                self.forget_lengths(facts, &mentioned)?;
                self.forget_local(facts, *dest)?;
                unwind
                    .and_then(|handler| handler.exception_local)
                    .map_or(Ok(()), |local| self.forget_local(facts, local))
            }
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => Ok(()),
        }
    }

    /// Adds what a `switch` on `cond` says on its `then` (`sense = true`) or
    /// `else` edge.
    ///
    /// The condition must be defined in `block` by a comparison (through any
    /// number of `!`) of two integer operands that nothing after the
    /// comparison in the block redefines, and any local on the way to it must
    /// be out of every closure's reach (`ok = i < n; f(); if (ok)`, where `f`
    /// sets `ok`); otherwise it says nothing.
    pub(super) fn apply_guard(
        &self,
        block: &BasicBlock,
        cond: &Operand,
        sense: bool,
        facts: &mut Facts,
    ) -> Reached {
        let Some((op, lhs, rhs)) = self.guard(block, cond) else {
            return Ok(());
        };
        let tested = if sense { Some(op) } else { op.negated() };
        let (Some(tested), Some(left), Some(right)) = (tested, self.term(&lhs), self.term(&rhs))
        else {
            return Ok(());
        };
        let column = left
            .local
            .or(right.local)
            .and_then(|local| self.columns.get(&local));
        let Some(zone) = column.and_then(|at| facts.zones.get_mut(at.group)) else {
            return Ok(());
        };
        comparison_facts(
            tested,
            (self.var(left), left.offset),
            (self.var(right), right.offset),
        )
        .into_iter()
        .flatten()
        .try_for_each(|known| zone.assume(known))
    }

    /// The comparison a `switch` condition tests, normalized so `true` means `lhs op rhs`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only `!` and a comparison define a guard; any other or future Rvalue defines none"
    )]
    fn guard(&self, block: &BasicBlock, cond: &Operand) -> Option<Comparison> {
        let statements = &block.statements;
        let mut target = cond.local()?;
        let mut negated = false;
        let mut cursor = statements.len();
        loop {
            if self.captured.contains(&target) {
                return None;
            }
            let (position, value) = statements
                .get(..cursor)?
                .iter()
                .enumerate()
                .rev()
                .find_map(|(position, statement)| match statement {
                    Statement::Assign { dest, value }
                    | Statement::AssignPlace {
                        place: Place::Local(dest),
                        value,
                    } if *dest == target => Some((position, value)),
                    Statement::Assign { .. }
                    | Statement::AssignPlace { .. }
                    | Statement::DictEntryUpdate { .. }
                    | Statement::StorageLive(_) => None,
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
                    self.term(lhs)?;
                    self.term(rhs)?;
                    let compared: Vec<LocalId> =
                        [lhs, rhs].into_iter().filter_map(Operand::local).collect();
                    let redefined =
                        statements
                            .iter()
                            .skip(position.saturating_add(1))
                            .any(|statement| {
                                statement
                                    .defs()
                                    .is_some_and(|dest| compared.contains(&dest))
                            });
                    if redefined {
                        return None;
                    }
                    let tested = if negated { op.negated()? } else { *op };
                    return Some((tested, lhs.clone(), rhs.clone()));
                }
                _ => return None,
            }
        }
    }
}

/// The facts of `left op right`, each a variable plus a constant (the model's
/// `comparison_facts`).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only `<`, `<=`, `>`, `>=` and equality give facts; `!=` and any other operator give none"
)]
pub(super) fn comparison_facts(
    op: BinOp,
    left: (Var, i64),
    right: (Var, i64),
) -> [Option<Fact>; 2] {
    let ((left_var, left_offset), (right_var, right_offset)) = (left, right);
    // `left_var - right_var <= right_offset - left_offset - strict`, and the
    // same with the sides exchanged.
    let below =
        |strict: i64| -> Bound { right_offset.checked_sub(left_offset)?.checked_sub(strict) };
    let above =
        |strict: i64| -> Bound { left_offset.checked_sub(right_offset)?.checked_sub(strict) };
    match op {
        BinOp::Lt => [Some(fact(left_var, right_var, below(1))), None],
        BinOp::Lte => [Some(fact(left_var, right_var, below(0))), None],
        BinOp::Gt => [Some(fact(right_var, left_var, above(1))), None],
        BinOp::Gte => [Some(fact(right_var, left_var, above(0))), None],
        BinOp::Eq | BinOp::StrictEq | BinOp::JsStrictEq | BinOp::JsLooseEq => [
            Some(fact(left_var, right_var, below(0))),
            Some(fact(right_var, left_var, above(0))),
        ],
        _ => [None, None],
    }
}

/// Which locals meet, as a union-find forest.
#[derive(Default)]
struct Groups {
    /// Parent of each local that is not a root.
    parents: HashMap<LocalId, LocalId>,
    /// Lists read with an integer index.
    read: Vec<LocalId>,
}

impl Groups {
    /// The representative of `local`'s group.
    fn root(&self, local: LocalId) -> LocalId {
        let mut root = local;
        while let Some(parent) = self.parents.get(&root) {
            root = *parent;
        }
        root
    }

    /// Puts `left` and `right` in one group.
    fn join(&mut self, left: LocalId, right: LocalId) {
        let (root, other) = (self.root(left), self.root(right));
        if root != other {
            self.parents.insert(root, other);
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
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only an integer or an integral float constant is an integer; any other constant is not"
)]
fn integral_constant(constant: &Constant) -> Option<i64> {
    match constant {
        Constant::Int(value) if value.unsigned_abs() <= EXACT_LIMIT.unsigned_abs() => Some(*value),
        Constant::Float(value)
            if value.is_finite()
                && value.fract() == 0.0
                && !(*value == 0.0 && value.is_sign_negative())
                && value.abs() <= 9_007_199_254_740_992.0 =>
        {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::as_conversions,
                reason = "value is integral and within 2^53, so it converts exactly"
            )]
            Some(*value as i64)
        }
        _ => None,
    }
}
