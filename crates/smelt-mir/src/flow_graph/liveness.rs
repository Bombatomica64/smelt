//! Which locals a body can still read after each of its statements.
//!
//! Backward liveness over the control-flow graph, through every edge a block
//! has: a loop's back edge, a call's unwind edge, and the catch and finally
//! continuations of a `yield`, which no terminator spells and which the emitter
//! leaves out ([`Liveness::of_terminators`]). A local a closure captures is
//! outside it; `private_locals` leaves those out.
//!
//! A field or a tuple item that a body reads on its own can have an entry beside
//! the one of its variable ([`Liveness::of_parts`]).
//!
//! Each block is summarised once, so the fixpoint walks no statement.

use super::LocalSet;
use super::parts::Parts;
use crate::capture_paths::reassigned_after;
use crate::definite_assignment::yield_edges;
use crate::{BasicBlock, BlockId, Edge, LocalId, Operand, Rvalue, Statement, Terminator};

#[cfg(test)]
mod tests;

/// The ways out of a block that a statement of it has.
type Leaves = fn(&Statement) -> Vec<Edge>;

/// The locals live on entry to every block of a body.
#[derive(Debug)]
pub struct Liveness {
    /// What is live on entry, by block position.
    entries: Vec<LocalSet>,
    /// Which edges of the statements it follows.
    leaves: Leaves,
    /// What has an entry beside the locals.
    parts: Parts,
}

/// One way out of a block.
struct Exit {
    /// The block it leads to.
    target: BlockId,
    /// What the block has written by then, the exit's own binding included.
    written: LocalSet,
}

impl Exit {
    /// The way out along `edge` once the block has written `written`.
    fn new(edge: &Edge, written: &LocalSet, parts: &Parts) -> Self {
        let mut before = written.clone();
        if let Some(local) = edge.defines {
            parts.whole(local, &mut |entry| before.insert(entry));
        }
        Self {
            target: edge.target,
            written: before,
        }
    }
}

/// A place in a block, for [`Liveness::walk_back`].
pub(crate) enum Point<'a> {
    /// The statement at an index.
    Statement(usize, &'a mut Statement),
    /// The terminator.
    Terminator(&'a mut Terminator),
}

impl Liveness {
    /// What is live on entry to every block of a body of `local_count` locals,
    /// along every edge, those of a `yield` included.
    #[must_use]
    pub fn of(blocks: &[BasicBlock], local_count: usize) -> Self {
        Self::along(blocks, local_count, yield_edges, Parts::default())
    }

    /// [`Self::of`], with an entry for each of `parts`.
    pub(crate) fn of_parts(blocks: &[BasicBlock], local_count: usize, parts: Parts) -> Self {
        Self::along(blocks, local_count, yield_edges, parts)
    }

    /// What has an entry beside the locals.
    pub(crate) const fn parts(&self) -> &Parts {
        &self.parts
    }

    /// [`Self::of`], along the edges the terminators name only.
    #[must_use]
    pub fn of_terminators(blocks: &[BasicBlock], local_count: usize) -> Self {
        Self::along(blocks, local_count, |_| Vec::new(), Parts::default())
    }

    /// The fixpoint along the edges of the terminators and those `leaves` gives
    /// a statement.
    fn along(blocks: &[BasicBlock], local_count: usize, leaves: Leaves, parts: Parts) -> Self {
        let mut entries = Vec::with_capacity(blocks.len());
        let mut exits = Vec::with_capacity(blocks.len());
        for block in blocks {
            let (read_first, ways_out) = summary(block, local_count, leaves, &parts);
            entries.push(read_first);
            exits.push(ways_out);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for (index, ways_out) in exits.iter().enumerate().rev() {
                // Out of the vector while it grows: a block that leads to
                // itself adds nothing it does not have.
                let Some(mut entry) = entries.get_mut(index).map(std::mem::take) else {
                    continue;
                };
                for exit in ways_out {
                    if let Some(target) = entries.get(exit.target.index()) {
                        changed |= entry.union_without(target, &exit.written);
                    }
                }
                if let Some(slot) = entries.get_mut(index) {
                    *slot = entry;
                }
            }
        }
        Self {
            entries,
            leaves,
            parts,
        }
    }

    /// Whether some path from the start of `block` reads `local` before writing
    /// it.
    #[must_use]
    pub fn at_entry(&self, block: BlockId, local: LocalId) -> bool {
        self.entries
            .get(block.index())
            .is_some_and(|live| live.contains(local))
    }

    /// Visits `block` from its end to its start, each point with what is live
    /// right after it on some way out of it.
    ///
    /// The visit may rewrite a point, but not what it reads or writes.
    pub(crate) fn walk_back(
        &self,
        block: &mut BasicBlock,
        mut visit: impl FnMut(Point<'_>, &LocalSet),
    ) {
        let mut live = LocalSet::default();
        if let Some(terminator) = &mut block.terminator {
            // Per edge: a call's `dest` is written only on its normal edge, so
            // the unwind edge keeps the OLD value of `dest` live (`x = f(x)` in
            // a `try` whose `catch` reads `x` must not move `x` into the call).
            for edge in terminator.edges() {
                self.add_entry(&edge, &mut live);
            }
            visit(Point::Terminator(terminator), &live);
            self.parts
                .read_by_terminator(terminator, &mut |entry| live.insert(entry));
        }
        for (index, statement) in block.statements.iter_mut().enumerate().rev() {
            let mut leaving = LocalSet::default();
            for edge in (self.leaves)(statement) {
                self.add_entry(&edge, &mut leaving);
            }
            live.union(&leaving);
            visit(Point::Statement(index, statement), &live);
            self.parts.written(statement, &mut |entry| {
                if !leaving.contains(entry) {
                    live.remove(entry);
                }
            });
            self.parts
                .read_by_statement(statement, &mut |entry| live.insert(entry));
        }
    }

    /// Adds to `live` what is live where `edge` leads, less what it binds.
    fn add_entry(&self, edge: &Edge, live: &mut LocalSet) {
        if let Some(entry) = self.entries.get(edge.target.index()) {
            let mut written = LocalSet::default();
            if let Some(local) = edge.defines {
                self.parts.whole(local, &mut |bound| written.insert(bound));
            }
            live.union_without(entry, &written);
        }
    }
}

/// The locals `block` reads before it writes them, and its ways out: its
/// terminator's and those `leaves` gives its statements.
fn summary(
    block: &BasicBlock,
    local_count: usize,
    leaves: Leaves,
    parts: &Parts,
) -> (LocalSet, Vec<Exit>) {
    let mut read_first = LocalSet::with_room(local_count);
    let mut written = LocalSet::with_room(local_count);
    let mut exits = Vec::new();
    for statement in &block.statements {
        parts.read_by_statement(statement, &mut |entry| {
            if !written.contains(entry) {
                read_first.insert(entry);
            }
        });
        for edge in leaves(statement) {
            exits.push(Exit::new(&edge, &written, parts));
        }
        parts.written(statement, &mut |entry| written.insert(entry));
    }
    if let Some(terminator) = &block.terminator {
        parts.read_by_terminator(terminator, &mut |entry| {
            if !written.contains(entry) {
                read_first.insert(entry);
            }
        });
        for edge in terminator.edges() {
            exits.push(Exit::new(&edge, &written, parts));
        }
    }
    (read_first, exits)
}

/// The locals only the body's own statements read and write: not one of
/// `captures`, whose storage outlives a call, and not the source of a capture
/// of a closure made in the body, which the closure reads whenever it runs.
pub(crate) fn private_locals(
    blocks: &[BasicBlock],
    local_count: usize,
    captures: &[LocalId],
) -> LocalSet {
    let mut private = own_locals(local_count, captures);
    closure_sources(blocks, &mut |local, _| private.remove(local));
    private
}

/// The locals a body gives up where it reads them for the last time.
#[derive(Debug)]
pub(crate) struct GivenUp {
    /// At any read.
    by_reads: LocalSet,
    /// Where a closure captures them.
    by_captures: LocalSet,
}

impl GivenUp {
    /// The locals `private`, wherever they are read.
    pub(crate) fn only(private: &LocalSet) -> Self {
        Self {
            by_reads: private.clone(),
            by_captures: private.clone(),
        }
    }

    /// [`private_locals`], and the variables closures capture that the body does
    /// not assign again. A closure has the value of such a one for itself, so
    /// what the body does with its own later is nothing to it. If a closure
    /// writes it (`shared`), the two hold one cell: the last closure takes the
    /// body's handle, and a read copies what is in the cell.
    pub(crate) fn of(
        blocks: &[BasicBlock],
        local_count: usize,
        captures: &[LocalId],
        shared: impl Fn(LocalId) -> bool,
    ) -> Self {
        let mut given_up = Self::only(&own_locals(local_count, captures));
        let mut asked = LocalSet::with_room(local_count);
        closure_sources(blocks, &mut |local, whole| {
            if asked.contains(local) {
                return;
            }
            asked.insert(local);
            let again = !whole
                || reassigned_after(blocks, local, |statement| {
                    captured_by(statement)
                        .iter()
                        .any(|capture| capture.local() == Some(local))
                });
            if again {
                given_up.by_captures.remove(local);
            }
            if again || shared(local) {
                given_up.by_reads.remove(local);
            }
        });
        given_up
    }

    /// Those of them that `statement` gives up.
    pub(crate) const fn by(&self, statement: &Statement) -> &LocalSet {
        if matches!(statement.value(), Some(Rvalue::Closure { .. })) {
            &self.by_captures
        } else {
            &self.by_reads
        }
    }

    /// Those of them that a terminator gives up.
    pub(crate) const fn by_terminators(&self) -> &LocalSet {
        &self.by_reads
    }
}

/// Every local of a body but `captures`.
fn own_locals(local_count: usize, captures: &[LocalId]) -> LocalSet {
    let mut own = LocalSet::all(local_count);
    for local in captures {
        own.remove(*local);
    }
    own
}

/// Calls `found` with each local a closure made in `blocks` captures, and with
/// whether it captures the variable itself, not a part of it.
fn closure_sources(blocks: &[BasicBlock], found: &mut dyn FnMut(LocalId, bool)) {
    for statement in blocks.iter().flat_map(|block| &block.statements) {
        for capture in captured_by(statement) {
            let whole = capture.local().is_some();
            capture.read_locals(&mut |local| found(local, whole));
        }
    }
}

/// What the closure that `statement` makes captures.
fn captured_by(statement: &Statement) -> &[Operand] {
    match statement.value() {
        Some(Rvalue::Closure { captures, .. }) => captures,
        _ => &[],
    }
}
