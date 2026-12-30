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
//! * every `number` temporary that only ever holds such an integer, a length or an
//!   integral constant ([`whole_temporaries`]): what `Array(n)` is given;
//! * one length per list-typed local `xs`: the `Vec` length of the buffer `xs`
//!   names right now.
//!
//! Lengths and `usize` locals are never negative.
//!
//! Variables that never meet in a definition, a comparison, a read or a store have
//! nothing to say about each other, so each connected *group* has its own small
//! [`Zone`], and a group without a list read or store has none.
//!
//! # Statements (whitelist)
//!
//! A statement is *neutral* when it can neither run source code nor change any
//! list's length: a copy, a constant, `+ - * / % < ...` and unary operators on
//! primitive operands, rounding, `len`, a primitive cast, a fresh list literal, an element
//! read of a list. Anything else is *opaque*, `xs.length = n` included. A store
//! `xs[i] = v` does what `v` does, and then writes: in place where the index is
//! proven in bounds, which changes no length, and otherwise it is opaque, since a
//! write at the end or past it grows the list. An opaque statement forgets
//! the length of every list that is not *confined* and of every list it is
//! given (`xs[i]` gives the element, not `xs`). A confined list (`list_escape`:
//! one local names its buffer, and no handle leaves the frame before a move of
//! that local, its last use) can only change length through a statement that
//! names it, so an opaque statement that does not name it cannot reach it. Calls, awaits and the unknown-variant default
//! fall in "opaque"; a newly added `Rvalue` variant is opaque until listed.
//!
//! Integer definitions: `x = c`, `x = y`, `x = a ± b` and `x = len xs` say what
//! `x` is. `x = a % b`, `a / b`, `a >> b` and `a & b` between machine integers say
//! what it is not above ([`shrink`](super::shrink)); where `a` is a sum and `>> 1`
//! or `/ 2` halves it, also how far `x` is from what was added. A cast between them says that
//! `x` is the same number if that fits. A list made by `Array(n)` has the length
//! `n`. Any other definition of a variable forgets it.
//!
//! # Branches
//!
//! A `switch` on a comparison of two integer operands (variables or integral
//! constants) adds the comparison on the `then` edge and its negation on the
//! `else` edge. `a < b` becomes `a - b <= -1`: both sides are integers, so the
//! strict inequality and the shifted one agree. `a != b` adds `a < b` where
//! `a <= b` is known, and the same the other way round. An integer tested by
//! itself (`!xs.length`) is compared with 0. Where a test of `a && b` holds, both do. Unproven `number` operands never
//! produce a fact.
//!
//! `a && b` is computed into a flag that a block of its own tests. An edge into
//! such a block leads on to the block the flag selects ([`Vars::exits`]), so
//! what `a` and `b` say is not lost where the two ways of computing it meet.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, IntWidth, PrimitiveCastOp, Type, TypeInterner, UnaryOp};

use super::super::integer_range::{Steps, read_beside_operands};
use super::Reach;
use super::shrink::{self, Operation};
use super::zone::{Bound, Fact, Reached, Var, ZERO, Zone, fact, plus};
use crate::{
    BasicBlock, BlockId, Constant, LocalDecl, LocalId, LocalKind, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// Largest magnitude of an integer constant used in a fact.
const EXACT_LIMIT: i64 = 1 << 53;

/// What is known at a program point: one [`Zone`] per group of variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::opt) struct Facts {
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
    /// Integer locals (their value) and list locals (their length) of the
    /// groups that have a list read or store.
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
    /// The width of each `FixedInt` local, and of each `number` taken for one.
    widths: HashMap<LocalId, IntWidth>,
    /// The temporaries that hold the sum of two locals which still hold what
    /// was added when the sum is read.
    sums: Steps,
    /// Whether there are such `number`s. Their operators are still JavaScript's.
    has_numbers: bool,
}

/// `local + offset`, or `offset` alone: an operand of the integer forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Term {
    /// The integer local, or the list whose length it is.
    local: Option<LocalId>,
    /// The constant part.
    offset: i64,
}

/// What an integer definition says.
#[derive(Debug, Clone, Copy)]
enum Definition {
    /// `x = left ± right`.
    Sum(Sum),
    /// `x = left op right`, for an operator that makes no number larger.
    Shrunk(Operation, Term, Term),
    /// `x = left + right >> 1` or `(left + right) / 2`: the operation on the
    /// sum, and what was added.
    Middle {
        /// Which of the two it is.
        operation: Operation,
        /// The sum.
        sum: Term,
        /// The constant that halves it.
        by: Term,
        /// The first number added.
        left: Term,
        /// The second number added.
        right: Term,
    },
    /// The low 32 bits of a wider integer.
    Cut(Term),
    /// A length some array can have, which is not negative.
    Length,
    /// The length of `Array(term)`. Where it is `checked`, a negative one throws,
    /// and otherwise it gives an empty list.
    Allocated {
        /// The length asked for.
        term: Term,
        /// Whether a length no list has throws.
        checked: bool,
    },
}

/// `left + right` or `left - right`.
#[derive(Debug, Clone, Copy)]
struct Sum {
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

impl Sum {
    /// `left + 0`.
    const fn copy(left: Term) -> Self {
        Self {
            left,
            right: constant_term(0),
            subtract: false,
        }
    }
}

impl Definition {
    /// `x = term`.
    const fn copy(term: Term) -> Self {
        Self::Sum(Sum::copy(term))
    }

    /// The terms it reads.
    fn terms(self) -> Vec<Term> {
        match self {
            Self::Sum(Sum { left, right, .. }) | Self::Shrunk(_, left, right) => vec![left, right],
            Self::Middle {
                sum, left, right, ..
            } => vec![sum, left, right],
            Self::Cut(term) | Self::Allocated { term, .. } => vec![term],
            Self::Length => Vec::new(),
        }
    }
}

impl Vars {
    /// The variables of a body. `reach` holds the captures the body takes from
    /// the one that made it; those of the closures it makes are added here.
    /// `integers` are `number` locals to treat as if they were integers.
    pub(super) fn new(
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
        types: &TypeInterner,
        reach: Reach,
        integers: &HashSet<LocalId>,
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
            widths: HashMap::new(),
            sums: read_beside_operands(blocks, locals, BinOp::Add),
            has_numbers: !integers.is_empty(),
        };
        vars.sums.retain(|_, sum| {
            [&sum.lhs, &sum.rhs]
                .into_iter()
                .filter_map(Operand::local)
                .all(|local| !vars.captured.contains(&local))
        });
        let is_primitive = |ty: Option<&Type>| {
            matches!(
                ty,
                Some(
                    Type::Float
                        | Type::Int
                        | Type::FixedInt(_)
                        | Type::Bool
                        | Type::String
                        | Type::Variants(_)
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
                Some(Type::FixedInt(width)) => {
                    tracked.push((local, *width == IntWidth::Usize));
                    vars.widths.insert(local, *width);
                }
                Some(Type::List(item)) => {
                    tracked.push((local, true));
                    vars.lists.insert(local);
                    if is_primitive(types.get(*item)) {
                        vars.primitive_elements.insert(local);
                    }
                }
                _ if integers.contains(&local) => {
                    tracked.push((local, false));
                    vars.widths.insert(local, IntWidth::I64);
                }
                _ => {}
            }
        }
        let whole = whole_temporaries(locals, blocks, types, &vars);
        tracked.extend(
            whole
                .into_iter()
                .filter(|(local, _)| !integers.contains(local)),
        );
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

    /// Records which locals of `block` meet, and which lists it reads or stores into.
    fn connect(&self, block: &BasicBlock, groups: &mut Groups) {
        let mut site = |place: Option<&Place>| {
            let mut read = place;
            while let Some(Place::Index { base, index, .. }) = read {
                if let Some(at) = self.index_term(*base, index) {
                    if let Some(local) = at.local {
                        groups.join(*base, local);
                    }
                    groups.read.push(*base);
                }
                read = index.place();
            }
        };
        for statement in &block.statements {
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                statement
            {
                value.reads(|operand| site(operand.place()));
            }
            if let Statement::AssignPlace { place, .. } = statement {
                site(Some(place));
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| site(operand.place()));
        }
        for statement in &block.statements {
            let (Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }) =
                statement
            else {
                continue;
            };
            if let Some(dest) = statement.defs()
                && self.columns.contains_key(&dest)
                && let Some(definition) = self.definition(value)
            {
                for local in definition.terms().iter().filter_map(|term| term.local) {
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

    /// An integer index into a tracked list: a `FixedInt` local or a constant.
    fn index_term(&self, base: LocalId, index: &Operand) -> Option<Term> {
        self.local_term(base, true)?;
        self.term(index).filter(|at| {
            at.local
                .is_none_or(|local| self.widths.contains_key(&local))
        })
    }

    /// Whether `facts` prove `0 <= index < len(base)`.
    pub(super) fn proves(&self, facts: &Facts, base: LocalId, index: &Operand) -> bool {
        let (Some(at), Some(len)) = (self.index_term(base, index), self.columns.get(&base)) else {
            return false;
        };
        facts.zones.get(len.group).is_some_and(|zone| {
            if at.local.is_some() {
                zone.in_bounds(self.var(at), len.var)
            } else {
                zone.constant_in_bounds(at.offset, len.var)
            }
        })
    }

    /// Adds to `facts` that no integer is outside the ends `known` gives it, as
    /// the bounds of `-x` and of `x`, and that no list is longer than `longest`.
    pub(super) fn confine(
        &self,
        facts: &mut Facts,
        longest: i64,
        known: impl Fn(LocalId) -> (Bound, Bound),
    ) -> Reached {
        for (local, Column { group, var }) in &self.columns {
            let (least, most) = if self.lists.contains(local) {
                (Some(0), Some(longest))
            } else {
                known(*local)
            };
            if let Some(zone) = facts.zones.get_mut(*group) {
                zone.assume(fact(ZERO, *var, least))?;
                zone.assume(fact(*var, ZERO, most))?;
            }
        }
        Ok(())
    }

    /// The bounds of `-local` and of `local`.
    pub(super) fn ends(&self, facts: &Facts, local: LocalId) -> (Bound, Bound) {
        self.columns
            .get(&local)
            .and_then(|at| Some((facts.zones.get(at.group)?, at.var)))
            .map_or((None, None), |(zone, var)| {
                (zone.bound(ZERO, var), zone.bound(var, ZERO))
            })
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
            } => Some(Definition::Sum(Sum {
                left: self.term(lhs)?,
                right: self.term(rhs)?,
                subtract: *op == BinOp::Sub,
            })),
            Rvalue::Binary { op, lhs, rhs } => {
                // On `number`s, `/` does not round and a bit operator cuts its
                // operands to 32 bits.
                let operation = Operation::of(*op)
                    .filter(|known| !self.has_numbers || *known == Operation::Remainder)?;
                let (left, right) = (self.term(lhs)?, self.term(rhs)?);
                // Between two constants it is still an operator on `number`s.
                let is_machine = |term: Term| {
                    term.local
                        .is_none_or(|local| self.widths.contains_key(&local))
                };
                if !is_machine(left)
                    || !is_machine(right)
                    || (left.local.is_none() && right.local.is_none())
                {
                    return None;
                }
                let halves = match operation {
                    Operation::Shift => right == constant_term(1),
                    Operation::Quotient => right == constant_term(2),
                    Operation::Remainder | Operation::Mask => false,
                };
                let added = left
                    .local
                    .filter(|_| halves)
                    .and_then(|local| self.sums.get(&local))
                    .and_then(|sum| Some((self.term(&sum.lhs)?, self.term(&sum.rhs)?)));
                Some(match added {
                    Some((first, second)) => Definition::Middle {
                        operation,
                        sum: left,
                        by: right,
                        left: first,
                        right: second,
                    },
                    None => Definition::Shrunk(operation, left, right),
                })
            }
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToInt32,
                operand,
            } => {
                let term = self.local_term(operand.local()?, false)?;
                Some(match self.widths.get(&term.local?)? {
                    IntWidth::I32 => Definition::copy(term),
                    IntWidth::I64 | IntWidth::Usize => Definition::Cut(term),
                })
            }
            // Exact: an integer local is within 2^53.
            Rvalue::PrimitiveCast {
                op:
                    PrimitiveCastOp::ToFloat
                    | PrimitiveCastOp::ToJsNumber
                    | PrimitiveCastOp::NumberOfAny,
                operand,
            } => self
                .local_term(operand.local()?, false)
                .map(Definition::copy),
            Rvalue::ArrayLength { .. } => Some(Definition::Length),
            Rvalue::ListFromLength {
                length,
                length_checked,
            } => Some(Definition::Allocated {
                term: self.term(length)?,
                checked: *length_checked,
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
            Rvalue::Unary { operand, .. }
            | Rvalue::PrimitiveCast { operand, .. }
            | Rvalue::NumericAbs { operand }
            | Rvalue::NumericRound { operand, .. }
            | Rvalue::NumericPredicate { operand, .. }
            | Rvalue::NumericUnaryFunc { operand, .. } => self.is_primitive(operand),
            // A fresh list, or an error; no getter runs.
            Rvalue::ListFromLength { length, .. } | Rvalue::ArrayLength { length } => {
                self.is_primitive(length)
            }
            // The `Vec` or string length; no getter runs.
            Rvalue::Len { operand } | Rvalue::IsEmpty { operand, .. } => operand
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
        self.update(facts, dest, |zone, var| match definition {
            Definition::Sum(sum) => self.set(zone, var, sum),
            Definition::Shrunk(operation, left, right) => shrink::shrink(
                zone,
                var,
                operation,
                (self.var(left), left.offset),
                (self.var(right), right.offset),
            ),
            Definition::Middle {
                operation,
                sum,
                by,
                left,
                right,
            } => {
                let of = |term: Term| (self.var(term), term.offset);
                let known = shrink::middle(zone, var, operation, of(left), of(right));
                shrink::shrink(zone, var, operation, of(sum), of(by))?;
                known.into_iter().try_for_each(|added| zone.assume(added))
            }
            Definition::Cut(term) => shrink::cut(zone, var, (self.var(term), term.offset)),
            Definition::Length => {
                zone.forget(var);
                zone.assume(fact(ZERO, var, Some(0)))
            }
            Definition::Allocated { term, checked } => {
                if checked || zone.implies(ZERO, self.var(term), term.offset) {
                    return self.set(zone, var, Sum::copy(term));
                }
                zone.forget(var);
                Ok(())
            }
        })
    }

    /// `var = left ± right` in `zone` (the model's `sum` and `difference`).
    ///
    /// A sum of two variables is not a difference bound. What the bounds of each
    /// operand say about `var` and the other one is.
    fn set(&self, zone: &mut Zone, var: Var, sum: Sum) -> Reached {
        let Sum {
            mut left,
            mut right,
            subtract,
        } = sum;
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
        self.evaluate(statement, facts)?;
        self.store(statement, facts)
    }

    /// Applies what computing the value of an assignment does, before it is
    /// stored: JavaScript evaluates the base and the index of `xs[i] = f()`, then
    /// `f()`, and only then looks whether `i` is in the list.
    pub(super) fn evaluate(&self, statement: &Statement, facts: &mut Facts) -> Reached {
        let (Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }) = statement
        else {
            return Ok(());
        };
        if self.is_neutral(value) {
            return Ok(());
        }
        let mut given = HashSet::new();
        value.reads(|operand| add_given(operand, &mut given));
        self.forget_lengths(facts, &given)
    }

    /// Applies the rest of a statement whose value is computed.
    pub(super) fn store(&self, statement: &Statement, facts: &mut Facts) -> Reached {
        match statement {
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => self.define(facts, *dest, value),
            // A write to a slot the list has: no list changes its length.
            Statement::AssignPlace {
                place: Place::Index { base, index, .. },
                ..
            } if self.proves(facts, *base, index) => Ok(()),
            Statement::AssignPlace { .. } => {
                self.forget_lengths(facts, &mentioned_locals(statement))
            }
            Statement::DictEntryUpdate { current, .. } => {
                self.forget_lengths(facts, &mentioned_locals(statement))?;
                self.forget_local(facts, *current)
            }
            Statement::StorageLive(_) => Ok(()),
        }
    }

    /// Applies a terminator's own effect (before its edges are taken): an
    /// opaque call or await, and the definition of its destination.
    pub(super) fn apply_terminator(&self, terminator: &Terminator, facts: &mut Facts) -> Reached {
        match terminator {
            Terminator::Call { dest, unwind, .. } | Terminator::Await { dest, unwind, .. } => {
                let mut given = HashSet::new();
                terminator.reads(|operand| add_given(operand, &mut given));
                if let Terminator::Call {
                    callee: crate::Callee::Op(op, _),
                    ..
                } = terminator
                {
                    op.reads(|operand| add_given(operand, &mut given));
                }
                self.forget_lengths(facts, &given)?;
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

    /// The edges out of `block`: each target, with the test that takes it.
    ///
    /// An edge into a block that does nothing but test a flag `block` has just
    /// set (`a && b` lowers to one) goes to the block the flag selects. A flag a
    /// closure shares may have changed since, and is left alone.
    pub(super) fn exits<'body>(
        &self,
        blocks: &'body [BasicBlock],
        block: &'body BasicBlock,
    ) -> Vec<Exit<'body>> {
        let Some(terminator) = &block.terminator else {
            return Vec::new();
        };
        let tested = match terminator {
            Terminator::Goto(target) => block_at(blocks, *target)
                .filter(|test| test.statements.is_empty())
                .and_then(|test| test.terminator.as_ref())
                .filter(|test| self.flag_set_in(block, test).is_some()),
            Terminator::Switch { .. } => Some(terminator),
            Terminator::Match { .. }
            | Terminator::Call { .. }
            | Terminator::Await { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => None,
        };
        if let Some(Terminator::Switch {
            cond,
            then_block,
            else_block,
        }) = tested
            && then_block != else_block
        {
            let decided = tested
                .filter(|test| !std::ptr::eq(*test, terminator))
                .and_then(|test| self.flag_set_in(block, test))
                .and_then(constant_bool);
            return [(*then_block, true), (*else_block, false)]
                .into_iter()
                .filter(|(_, sense)| decided.is_none_or(|flag| flag == *sense))
                .map(|(target, sense)| Exit {
                    target,
                    test: Some((cond, sense)),
                })
                .collect();
        }
        let mut targets = terminator.successors();
        targets.dedup();
        targets
            .into_iter()
            .map(|target| Exit { target, test: None })
            .collect()
    }

    /// What `block` last sets the flag to that the `switch` `test` reads, if it does.
    fn flag_set_in<'body>(
        &self,
        block: &'body BasicBlock,
        test: &Terminator,
    ) -> Option<&'body Rvalue> {
        let Terminator::Switch { cond, .. } = test else {
            return None;
        };
        let flag = cond.local().filter(|flag| !self.captured.contains(flag))?;
        last_definition(&block.statements, flag).map(|(_, value)| value)
    }

    /// Adds what a `switch` on `cond` says on its `then` (`sense = true`) or
    /// `else` edge.
    ///
    /// The condition must be defined in `block` by a comparison (through any
    /// number of `!`) of two integer operands that nothing after the
    /// comparison in the block redefines, and any local on the way to it must
    /// be out of every closure's reach (`ok = i < n; f(); if (ok)`, where `f`
    /// sets `ok`); otherwise it says nothing. Where `a && b` holds, both do.
    pub(super) fn apply_guard(
        &self,
        block: &BasicBlock,
        cond: &Operand,
        sense: bool,
        facts: &mut Facts,
    ) -> Reached {
        let mut tests = Vec::new();
        self.guards(block, block.statements.len(), (cond, sense), &mut tests);
        tests.into_iter().try_for_each(|(tested, lhs, rhs)| {
            let (Some(left), Some(right)) = (self.term(&lhs), self.term(&rhs)) else {
                return Ok(());
            };
            let column = left
                .local
                .or(right.local)
                .and_then(|local| self.columns.get(&local));
            let Some(zone) = column.and_then(|at| facts.zones.get_mut(at.group)) else {
                return Ok(());
            };
            assume_comparison(
                zone,
                tested,
                (self.var(left), left.offset),
                (self.var(right), right.offset),
            )
        })
    }

    /// Adds to `tests` the comparisons that hold where `cond`, as it is after
    /// the first `cursor` statements of `block`, is `sense`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only a copy, `!`, `&&` and a comparison define a guard; any other or future Rvalue defines none"
    )]
    fn guards(
        &self,
        block: &BasicBlock,
        mut cursor: usize,
        (cond, mut sense): (&Operand, bool),
        tests: &mut Vec<Comparison>,
    ) {
        let statements = &block.statements;
        // Whether a statement from `from` on writes one of `compared`.
        let redefined = |from: usize, compared: &[LocalId]| {
            statements.iter().skip(from).any(|statement| {
                statement
                    .defs()
                    .is_some_and(|dest| compared.contains(&dest))
            })
        };
        let mut next = cond.local();
        while let Some(target) = next.filter(|local| !self.captured.contains(local)) {
            if self.local_term(target, false).is_some() {
                // An integer is true unless it is 0.
                if !redefined(cursor, &[target]) {
                    let tested = if sense { BinOp::NotEq } else { BinOp::Eq };
                    let zero = Operand::Const(Constant::Int(0));
                    tests.push((tested, Operand::Copy(Place::Local(target)), zero));
                }
                return;
            }
            let Some((position, value)) = statements
                .get(..cursor)
                .and_then(|before| last_definition(before, target))
            else {
                return;
            };
            cursor = position;
            next = match value {
                Rvalue::Use(operand) => operand.local(),
                Rvalue::Unary {
                    op: UnaryOp::Not,
                    operand,
                } => {
                    sense = !sense;
                    operand.local()
                }
                Rvalue::Binary {
                    op: BinOp::And,
                    lhs,
                    rhs,
                } if sense => {
                    for joined in [lhs, rhs] {
                        self.guards(block, position, (joined, true), tests);
                    }
                    return;
                }
                Rvalue::Binary { op, lhs, rhs } if op.is_comparison() => {
                    let compared: Vec<LocalId> =
                        [lhs, rhs].into_iter().filter_map(Operand::local).collect();
                    let holds = if sense { Some(*op) } else { op.negated() };
                    if let Some(tested) = holds
                        && !redefined(position.saturating_add(1), &compared)
                    {
                        tests.push((tested, lhs.clone(), rhs.clone()));
                    }
                    return;
                }
                _ => return,
            };
        }
    }
}

/// Adds to `given` the locals that `operand` hands to an operation. Of `xs[i]` that
/// is the element, and no operation on it changes the length of `xs`.
fn add_given(operand: &Operand, given: &mut HashSet<LocalId>) {
    if !matches!(operand.place(), Some(Place::Index { .. })) {
        operand.read_locals(&mut |local| {
            given.insert(local);
        });
    }
}

/// The `number` temporaries that only ever hold an integer within `2^53`, and
/// whether it is never negative: every definition is a `FixedInt` local, the length
/// of a string or a collection, or an integral constant. One a closure shares is left out.
fn whole_temporaries(
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    types: &TypeInterner,
    vars: &Vars,
) -> Vec<(LocalId, bool)> {
    // An erased value answers whatever its `length` property is.
    let is_counted = |local: LocalId| {
        matches!(
            locals
                .get(local.index())
                .and_then(|decl| types.get(decl.ty)),
            Some(Type::String | Type::List(_) | Type::Set(_) | Type::JsMap(..) | Type::Dict(..))
        )
    };
    // What each temporary has been seen to hold: `None` when it may be anything.
    let mut seen: HashMap<LocalId, Option<bool>> = HashMap::new();
    let mut define = |local: LocalId, never_negative: Option<bool>| {
        let known = seen.entry(local).or_insert(Some(true));
        *known = known.zip(never_negative).map(|(one, other)| one && other);
    };
    for block in blocks {
        for statement in &block.statements {
            let Some(dest) = statement.defs() else {
                continue;
            };
            let assigned = match statement {
                Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
                    whole_value(value, vars, is_counted)
                }
                Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => None,
            };
            define(dest, assigned);
        }
        if let Some(terminator) = &block.terminator {
            if let Some(dest) = terminator.defs() {
                define(dest, None);
            }
            if let Terminator::Call {
                unwind: Some(handler),
                ..
            }
            | Terminator::Await {
                unwind: Some(handler),
                ..
            } = terminator
                && let Some(local) = handler.exception_local
            {
                define(local, None);
            }
        }
    }
    let mut whole: Vec<(LocalId, bool)> = seen
        .into_iter()
        .filter_map(|(local, held)| Some((local, held?)))
        .filter(|(local, _)| {
            !vars.captured.contains(local)
                && locals.get(local.index()).is_some_and(|decl| {
                    matches!(decl.kind, LocalKind::Temp) && types.get(decl.ty) == Some(&Type::Float)
                })
        })
        .collect();
    whole.sort_by_key(|(local, _)| local.0);
    whole
}

/// Whether `value` is an integer within `2^53`: then whether it is never negative.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only the listed forms are integers; any other or future Rvalue may be any number"
)]
fn whole_value(value: &Rvalue, vars: &Vars, is_counted: impl Fn(LocalId) -> bool) -> Option<bool> {
    match value {
        Rvalue::Len { operand } => operand.local().is_some_and(is_counted).then_some(true),
        Rvalue::Use(Operand::Const(constant)) => {
            integral_constant(constant).map(|integer| integer >= 0)
        }
        Rvalue::PrimitiveCast {
            op:
                PrimitiveCastOp::ToFloat | PrimitiveCastOp::ToJsNumber | PrimitiveCastOp::NumberOfAny,
            operand,
        } => vars
            .widths
            .get(&operand.local()?)
            .map(|width| *width == IntWidth::Usize),
        _ => None,
    }
}

/// The last statement of `statements` that defines `local`, and what as.
fn last_definition(statements: &[Statement], local: LocalId) -> Option<(usize, &Rvalue)> {
    statements
        .iter()
        .enumerate()
        .rev()
        .find_map(|(position, statement)| match statement {
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } if *dest == local => Some((position, value)),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
}

/// `left op right` holds in `zone` from here on, each side a variable plus a
/// constant.
pub(super) fn assume_comparison(
    zone: &mut Zone,
    op: BinOp,
    left: (Var, i64),
    right: (Var, i64),
) -> Reached {
    if matches!(
        op,
        BinOp::NotEq | BinOp::StrictNotEq | BinOp::JsStrictNotEq | BinOp::JsLooseNotEq
    ) {
        return right
            .1
            .checked_sub(left.1)
            .map_or(Ok(()), |apart| zone.differ(left.0, right.0, apart));
    }
    comparison_facts(op, left, right)
        .into_iter()
        .flatten()
        .try_for_each(|known| zone.assume(known))
}

/// The facts of `left op right`, each a variable plus a constant (the model's
/// `comparison_facts`).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only `<`, `<=`, `>`, `>=` and equality give facts by themselves; any other operator gives none"
)]
fn comparison_facts(op: BinOp, left: (Var, i64), right: (Var, i64)) -> [Option<Fact>; 2] {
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

/// One edge of the control-flow graph.
pub(super) struct Exit<'body> {
    /// The block it enters.
    pub(super) target: BlockId,
    /// The condition tested on the way, and how it came out.
    pub(super) test: Option<(&'body Operand, bool)>,
}

/// The block of `id`.
fn block_at(blocks: &[BasicBlock], id: BlockId) -> Option<&BasicBlock> {
    blocks.get(usize::try_from(id.0).ok()?)
}

/// The constant a flag is set to.
const fn constant_bool(value: &Rvalue) -> Option<bool> {
    if let Rvalue::Use(Operand::Const(Constant::Bool(flag))) = value {
        Some(*flag)
    } else {
        None
    }
}

/// Which locals meet, as a union-find forest.
#[derive(Default)]
struct Groups {
    /// Parent of each local that is not a root.
    parents: HashMap<LocalId, LocalId>,
    /// Lists read or stored into with an integer index.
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
