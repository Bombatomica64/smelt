//! Loops that count up to the length of an array they allocated.
//!
//! ```text
//! out = list_from_length n checked       m = array_length n
//! ..                                =>   out = list_from_length m checked
//! t = i < n                              ..
//!                                        t = i < m
//! ```
//!
//! `new Array(n)` throws unless `n` is a whole number that an array can have as
//! its length. So wherever it has returned, `n` is one, whatever is known of it
//! before. Nothing else says so of a parameter, and a counter compared with an
//! unknown `number` keeps its `f64`. With `m` in its place the counter is one of
//! integers, and `i < m` says that `i` is in `out`.
//!
//! # Requirements
//!
//! Behaviour: `m` equals `n` where it is compared. `array_length n` throws what
//! the allocation throws, right before it, and gives `n`. That `n` still has that
//! value, or that another local has a copy of it, is what [`Equal`] knows: which
//! locals hold equal numbers at each point, on every path to it. The two may
//! differ in the sign of a zero, which no comparison sees, nor a sum with a
//! constant that is not zero, and nothing else reads `m`. The rules are proved in `proofs/src/Copies.antt`.
//!
//! Types: `m` is a new `number`, which the pass retypes with the counter.

use std::collections::{BTreeMap, HashMap, HashSet};

use smelt_hir::{BinOp, TypeId, TypeInterner};

use super::{BodyMut, KnownParameters, LocalSet, Plan, Prepared, integral_constant, parameters};
use crate::flow_graph::FlowGraph;
use crate::{
    BasicBlock, LocalDecl, LocalId, LocalInit, LocalKind, Operand, Place, Rvalue, Statement,
    Terminator,
};

#[cfg(test)]
mod tests;

/// What is known on entry to each block that a run reaches.
type Entries = Vec<Option<Equal>>;

/// A statement's block, and its position there.
type At = (usize, usize);

/// An operation that can read an allocated length in place of an equal number.
struct Use {
    /// The statement.
    at: At,
    /// The number it reads.
    number: LocalId,
    /// Whether that is the right operand.
    is_right: bool,
    /// What has to be a counter for this to gain anything: the other operand of
    /// a comparison, or the result of an addition.
    counter: Option<LocalId>,
    /// The position of the allocation among those of the body.
    allocation: usize,
}

/// Which locals hold equal numbers: per local, the first one equal to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Equal(Vec<usize>);

impl Equal {
    /// Nothing is known of any of `count` locals.
    pub(super) fn unknown(count: usize) -> Self {
        Self((0..count).collect())
    }

    /// The first local equal to `local`.
    fn first(&self, local: usize) -> usize {
        self.0.get(local).copied().unwrap_or(local)
    }

    /// Whether `left` and `right` are known to be equal.
    pub(super) fn holds(&self, left: usize, right: usize) -> bool {
        self.first(left) == self.first(right)
    }

    /// `local` gets a value nothing is known of.
    pub(super) fn forget(&mut self, local: usize) {
        if self.first(local) == local {
            let mut heir = None;
            for (at, first) in self.0.iter_mut().enumerate() {
                if *first == local && at != local {
                    *first = *heir.get_or_insert(at);
                }
            }
        }
        if let Some(first) = self.0.get_mut(local) {
            *first = local;
        }
    }

    /// `local` gets the value of `source`.
    pub(super) fn copy(&mut self, local: usize, source: usize) {
        if local == source {
            return;
        }
        self.forget(local);
        let first = self.first(source);
        let least = first.min(local);
        for (at, known) in self.0.iter_mut().enumerate() {
            if *known == first || at == local {
                *known = least;
            }
        }
    }

    /// What both `self` and `other` know.
    pub(super) fn merge(&self, other: &Self) -> Self {
        let mut firsts = HashMap::new();
        Self(
            self.0
                .iter()
                .zip(&other.0)
                .enumerate()
                .map(|(at, (one, two))| *firsts.entry((*one, *two)).or_insert(at))
                .collect(),
        )
    }
}

/// Splits the check from each allocation of `body` whose length a counter starts
/// from or is compared with, and lets the counter read the result.
pub(super) fn split_lengths(body: &mut BodyMut<'_>, types: &TypeInterner, float: TypeId) {
    let numbers = own_numbers(body, float);
    let mut allocations: Vec<(At, LocalId)> = Vec::new();
    for (block, data) in body.blocks.iter().enumerate() {
        for (position, statement) in data.statements.iter().enumerate() {
            if let Some(length) = statement.value().and_then(checked_length)
                && let Some(local) = length.local()
                && numbers.get(local.index()) == Some(&true)
            {
                allocations.push(((block, position), local));
            }
        }
    }
    if allocations.is_empty() {
        return;
    }
    let copies = Copies {
        blocks: body.blocks,
        numbers: &numbers,
        allocations: &allocations,
    };
    let mut uses = copies.uses(body.entry.index());
    if uses.is_empty() {
        return;
    }
    // Only a counter gains by it. Which locals can be one is only known once
    // the lengths are in place, so they are, in a copy of the body.
    let (mut locals, mut blocks) = (body.locals.clone(), body.blocks.clone());
    rewrite(&mut locals, &mut blocks, &uses, &allocations, float);
    let trial = BodyMut {
        function: body.function,
        callback: body.callback,
        excluded: body.excluded.clone(),
        shared: body.shared.clone(),
        locals: &mut locals,
        blocks: &mut blocks,
        entry: body.entry,
    };
    let counters = Prepared::new(&trial, float).candidates;
    uses.retain(|found| found.counter.is_some_and(|local| counters.contains(local)));
    if uses.is_empty() {
        return;
    }
    // A length that is an integer anyway says what the check does.
    let known = own_integers(body, types, float);
    uses.retain(|found| !known.contains(&found.number));
    rewrite(body.locals, body.blocks, &uses, &allocations, float);
}

/// The locals of `body` that hold integers, whatever its callers give it.
fn own_integers(body: &BodyMut<'_>, types: &TypeInterner, float: TypeId) -> LocalSet {
    let prepared = Prepared::new(body, float);
    let view = parameters::Body {
        function: body.function,
        index: body.callback.map(|(_, local)| local),
        blocks: body.blocks.as_slice(),
        prepared: &prepared,
    };
    parameters::solve(&[view], &KnownParameters::new())
        .first()
        .map_or_default(|solution| {
            let plan = Plan::new(body, types, &prepared, solution, &HashSet::new());
            plan.widths.into_keys().collect()
        })
}

/// Makes each of `uses` read the length of its allocation, a new local.
fn rewrite(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    uses: &[Use],
    allocations: &[(At, LocalId)],
    float: TypeId,
) {
    let Some(span) = blocks.first().map(|block| block.span) else {
        return;
    };
    let mut lengths: BTreeMap<usize, LocalId> = BTreeMap::new();
    for found in uses {
        let length = *lengths.entry(found.allocation).or_insert_with(|| {
            let local = LocalId(u32::try_from(locals.len()).unwrap_or(u32::MAX));
            locals.push(LocalDecl {
                ty: float,
                kind: LocalKind::Temp,
                span,
                init: LocalInit::Definite,
            });
            local
        });
        if let Some(Rvalue::Binary { lhs, rhs, .. }) =
            statement_at(blocks, found.at).and_then(Statement::value_mut)
        {
            let side = if found.is_right { rhs } else { lhs };
            *side = Operand::Copy(Place::Local(length));
        }
    }
    // Backwards, so that what is inserted moves no allocation still to come.
    for (allocation, local) in lengths.into_iter().rev() {
        let Some((at, _)) = allocations.get(allocation) else {
            continue;
        };
        let asked = statement_at(blocks, *at)
            .and_then(Statement::value_mut)
            .and_then(checked_length_mut)
            .map(|length| std::mem::replace(length, Operand::Copy(Place::Local(local))));
        if let (Some(length), Some(block)) = (asked, blocks.get_mut(at.0)) {
            block.statements.insert(
                at.1,
                Statement::Assign {
                    dest: local,
                    value: Rvalue::ArrayLength { length },
                },
            );
        }
    }
    drop_unread_copies(blocks, locals, uses);
}

/// Per local, whether it is a `number` that only `body` writes. A closure can
/// write what it captures, wherever it runs.
fn own_numbers(body: &BodyMut<'_>, float: TypeId) -> Vec<bool> {
    let mut shared = body.shared.clone();
    for statement in body.blocks.iter().flat_map(|block| &block.statements) {
        if let Some(Rvalue::Closure { captures, .. }) = statement.value() {
            shared.extend(captures.iter().filter_map(Operand::local));
        }
    }
    let mut own: Vec<bool> = body.locals.iter().map(|decl| decl.ty == float).collect();
    for local in shared {
        if let Some(flag) = own.get_mut(local.index()) {
            *flag = false;
        }
    }
    own
}

/// Removes each copy into a temporary that only one of `uses` read.
fn drop_unread_copies(blocks: &mut [BasicBlock], locals: &[LocalDecl], uses: &[Use]) {
    let mut unread: LocalSet = uses
        .iter()
        .map(|found| found.number)
        .filter(|local| {
            locals
                .get(local.index())
                .is_some_and(|decl| matches!(decl.kind, LocalKind::Temp))
        })
        .collect();
    let mut read = |local| {
        unread.remove(&local);
    };
    for block in &*blocks {
        for statement in &block.statements {
            statement.read_locals(&mut read);
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| operand.read_locals(&mut read));
        }
    }
    for block in blocks {
        block.statements.retain(|statement| {
            !matches!(statement, Statement::Assign { dest, value: Rvalue::Use(operand) }
                if operand.local().is_some() && unread.contains(dest))
        });
    }
}

/// The analysis of which numbers are equal in one body.
struct Copies<'body> {
    /// The body's blocks.
    blocks: &'body [BasicBlock],
    /// Per local, whether its values are followed; see [`own_numbers`]. The
    /// length of each allocation counts as a local after them.
    numbers: &'body [bool],
    /// The checked allocations, and the local that each takes its length from.
    allocations: &'body [(At, LocalId)],
}

impl Copies<'_> {
    /// The position that stands for the length of `allocation`.
    const fn length_of(&self, allocation: usize) -> usize {
        self.numbers.len().saturating_add(allocation)
    }

    /// Whether the values of `local` are followed.
    fn is_followed(&self, local: LocalId) -> bool {
        self.numbers.get(local.index()) == Some(&true)
    }

    /// Applies the statement at `at`.
    fn apply(&self, at: At, statement: &Statement, equal: &mut Equal) {
        let asked = self.allocations.iter().enumerate();
        for (allocation, (_, length)) in asked.filter(|(_, (site, _))| *site == at) {
            equal.copy(self.length_of(allocation), length.index());
        }
        if let Some(dest) = statement.defs().filter(|dest| self.is_followed(*dest)) {
            let copied = match statement.value() {
                Some(Rvalue::Use(operand)) if statement.assigned_local().is_some() => {
                    operand.local().filter(|source| self.is_followed(*source))
                }
                _ => None,
            };
            match copied {
                Some(source) => equal.copy(dest.index(), source.index()),
                None => equal.forget(dest.index()),
            }
        }
    }

    /// What is known on entry to each block; `None` where no run arrives.
    fn solve(&self, entry: usize) -> Entries {
        let graph = FlowGraph::of_terminators(self.blocks, entry);
        let order = graph.reverse_post_order();
        let predecessors = graph.predecessors();
        let unknown = Equal::unknown(self.length_of(self.allocations.len()));
        // A throw can leave its block anywhere.
        let handlers: Vec<usize> = self
            .blocks
            .iter()
            .filter_map(|block| match block.terminator.as_ref()? {
                Terminator::Call { unwind, .. } | Terminator::Await { unwind, .. } => {
                    Some(unwind.as_ref()?.catch_block.index())
                }
                Terminator::Goto(_)
                | Terminator::Switch { .. }
                | Terminator::Match { .. }
                | Terminator::Return(_)
                | Terminator::Throw(_) => None,
            })
            .collect();
        let mut entries: Entries = vec![None; self.blocks.len()];
        let mut exits = entries.clone();
        loop {
            let mut changed = false;
            for &block in &order {
                let incoming = if block == entry || handlers.contains(&block) {
                    Some(unknown.clone())
                } else {
                    predecessors
                        .get(block)
                        .into_iter()
                        .flatten()
                        .filter_map(|from| exits.get(*from)?.clone())
                        .reduce(|one, other| one.merge(&other))
                };
                let Some(state) = incoming else { continue };
                let Some(known) = entries.get_mut(block) else {
                    continue;
                };
                if known.as_ref() == Some(&state) {
                    continue;
                }
                *known = Some(state.clone());
                changed = true;
                if let Some(exit) = exits.get_mut(block) {
                    *exit = Some(self.exit(block, state));
                }
            }
            // Each round can only forget, so this ends.
            if !changed {
                return entries;
            }
        }
    }

    /// What is known at the end of `block`.
    fn exit(&self, block: usize, mut equal: Equal) -> Equal {
        let Some(data) = self.blocks.get(block) else {
            return equal;
        };
        for (position, statement) in data.statements.iter().enumerate() {
            self.apply((block, position), statement, &mut equal);
        }
        if let Some(dest) = data.terminator.as_ref().and_then(Terminator::defs) {
            equal.forget(dest.index());
        }
        equal
    }

    /// The operations on a number equal to an allocated length that cannot tell
    /// the two apart: an ordering, and adding or subtracting a constant that is
    /// not zero. (`-0 - 0` is `-0`, and `0 - 0` is `0`.)
    fn uses(&self, entry: usize) -> Vec<Use> {
        let mut uses = Vec::new();
        for (block, state) in self.solve(entry).into_iter().enumerate() {
            let (Some(mut equal), Some(data)) = (state, self.blocks.get(block)) else {
                continue;
            };
            for (position, statement) in data.statements.iter().enumerate() {
                let at = (block, position);
                if let Some(Rvalue::Binary { op, lhs, rhs }) = statement.value() {
                    for (operand, other, is_right) in [(lhs, rhs, false), (rhs, lhs, true)] {
                        let is_ordering =
                            matches!(op, BinOp::Lt | BinOp::Lte | BinOp::Gt | BinOp::Gte);
                        let counter = if is_ordering {
                            other.local()
                        } else if matches!(op, BinOp::Add | BinOp::Sub) && is_step(other) {
                            statement.assigned_local()
                        } else {
                            None
                        };
                        let Some(number) = operand.local().filter(|_| counter.is_some()) else {
                            continue;
                        };
                        let allocation = (0..self.allocations.len())
                            .find(|found| equal.holds(number.index(), self.length_of(*found)));
                        uses.extend(allocation.map(|found| Use {
                            at,
                            number,
                            is_right,
                            counter,
                            allocation: found,
                        }));
                    }
                }
                self.apply(at, statement, &mut equal);
            }
        }
        uses
    }
}

/// Whether `operand` is a whole number other than zero.
fn is_step(operand: &Operand) -> bool {
    matches!(operand, Operand::Const(constant)
        if integral_constant(constant).is_some_and(|value| value != 0))
}

/// The length an allocation asks for, if one no array has makes it throw.
const fn checked_length(value: &Rvalue) -> Option<&Operand> {
    if let Rvalue::ListFromLength {
        length,
        length_checked: true,
    }
    | Rvalue::ListWithCapacity {
        capacity: length,
        capacity_checked: true,
    } = value
    {
        Some(length)
    } else {
        None
    }
}

/// [`checked_length`], to rewrite.
const fn checked_length_mut(value: &mut Rvalue) -> Option<&mut Operand> {
    if let Rvalue::ListFromLength {
        length,
        length_checked: true,
    }
    | Rvalue::ListWithCapacity {
        capacity: length,
        capacity_checked: true,
    } = value
    {
        Some(length)
    } else {
        None
    }
}

/// The statement at `at`.
fn statement_at(blocks: &mut [BasicBlock], at: At) -> Option<&mut Statement> {
    blocks.get_mut(at.0)?.statements.get_mut(at.1)
}
