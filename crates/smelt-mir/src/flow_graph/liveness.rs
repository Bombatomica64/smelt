//! Which locals a body can still read after each of its statements.
//!
//! Backward liveness over the control-flow graph, through every edge a block
//! has: a loop's back edge, a call's unwind edge, and the catch and finally
//! continuations of a `yield`, which no terminator spells and which the emitter
//! leaves out ([`Liveness::of_terminators`]). A local a closure captures is
//! outside it; `private_locals` leaves those out.
//!
//! Each block is summarised once, so the fixpoint walks no statement.

use super::LocalSet;
use crate::definite_assignment::yield_edges;
use crate::{BasicBlock, BlockId, Edge, LocalId, Rvalue, Statement, Terminator};

#[cfg(test)]
mod tests;

/// The locals live on entry to every block of a body.
#[derive(Debug)]
pub struct Liveness {
    /// What is live on entry, by block position.
    entries: Vec<LocalSet>,
    /// The ways out of a block that a statement of it has.
    leaves: fn(&Statement) -> Vec<Edge>,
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
    fn new(edge: &Edge, written: &LocalSet) -> Self {
        let mut before = written.clone();
        if let Some(local) = edge.defines {
            before.insert(local);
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
        Self::along(blocks, local_count, yield_edges)
    }

    /// [`Self::of`], along the edges the terminators name only.
    #[must_use]
    pub fn of_terminators(blocks: &[BasicBlock], local_count: usize) -> Self {
        Self::along(blocks, local_count, |_| Vec::new())
    }

    /// The fixpoint along the edges of the terminators and those `leaves` gives
    /// a statement.
    fn along(
        blocks: &[BasicBlock],
        local_count: usize,
        leaves: fn(&Statement) -> Vec<Edge>,
    ) -> Self {
        let mut entries = Vec::with_capacity(blocks.len());
        let mut exits = Vec::with_capacity(blocks.len());
        for block in blocks {
            let (read_first, ways_out) = summary(block, local_count, leaves);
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
        Self { entries, leaves }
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
            terminator.read_locals(|local| live.insert(local));
        }
        for (index, statement) in block.statements.iter_mut().enumerate().rev() {
            let mut leaving = LocalSet::default();
            for edge in (self.leaves)(statement) {
                self.add_entry(&edge, &mut leaving);
            }
            live.union(&leaving);
            visit(Point::Statement(index, statement), &live);
            if let Some(dest) = statement.defs()
                && !leaving.contains(dest)
            {
                live.remove(dest);
            }
            statement.read_locals(|local| live.insert(local));
        }
    }

    /// Adds to `live` what is live where `edge` leads, less what it binds.
    fn add_entry(&self, edge: &Edge, live: &mut LocalSet) {
        if let Some(entry) = self.entries.get(edge.target.index()) {
            let mut written = LocalSet::default();
            if let Some(local) = edge.defines {
                written.insert(local);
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
    leaves: fn(&Statement) -> Vec<Edge>,
) -> (LocalSet, Vec<Exit>) {
    let mut read_first = LocalSet::with_room(local_count);
    let mut written = LocalSet::with_room(local_count);
    let mut exits = Vec::new();
    for statement in &block.statements {
        statement.read_locals(|local| {
            if !written.contains(local) {
                read_first.insert(local);
            }
        });
        for edge in leaves(statement) {
            exits.push(Exit::new(&edge, &written));
        }
        if let Some(dest) = statement.defs() {
            written.insert(dest);
        }
    }
    if let Some(terminator) = &block.terminator {
        terminator.read_locals(|local| {
            if !written.contains(local) {
                read_first.insert(local);
            }
        });
        for edge in terminator.edges() {
            exits.push(Exit::new(&edge, &written));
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
    let mut private = LocalSet::all(local_count);
    for local in captures {
        private.remove(*local);
    }
    for statement in blocks.iter().flat_map(|block| &block.statements) {
        if let Some(Rvalue::Closure {
            captures: sources, ..
        }) = statement.value()
        {
            for capture in sources {
                capture.read_locals(&mut |local| private.remove(local));
            }
        }
    }
    private
}
