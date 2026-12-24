//! Which locals a body can still read after each of its statements.
//!
//! Backward liveness over the control-flow graph, through every edge a block
//! has: a loop's back edge, a call's unwind edge, and the catch and finally
//! continuations of a `yield`, which no terminator spells. A local a closure
//! captures is outside it; [`private_locals`] leaves those out.
//!
//! Each block is summarised once, so the fixpoint walks no statement.

use std::collections::HashMap;

use crate::{BasicBlock, BlockId, Edge, LocalId, Rvalue, Statement, Terminator};

/// A set of the locals of one body, one bit per local.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct LocalSet(Vec<u64>);

impl LocalSet {
    /// The empty set, with room for `count` locals.
    fn new(count: usize) -> Self {
        Self(vec![0; count.div_ceil(64)])
    }

    /// The word and mask of `local`.
    fn bit(local: LocalId) -> Option<(usize, u64)> {
        let index = usize::try_from(local.0).ok()?;
        let shift = u32::try_from(index.checked_rem(64)?).ok()?;
        Some((index.checked_div(64)?, 1_u64.checked_shl(shift)?))
    }

    /// Whether `local` is in the set.
    pub(super) fn contains(&self, local: LocalId) -> bool {
        Self::bit(local)
            .is_some_and(|(word, mask)| self.0.get(word).is_some_and(|bits| bits & mask != 0))
    }

    /// Adds `local`.
    pub(super) fn insert(&mut self, local: LocalId) {
        if let Some((word, mask)) = Self::bit(local) {
            if self.0.len() <= word {
                self.0.resize(word.saturating_add(1), 0);
            }
            if let Some(bits) = self.0.get_mut(word) {
                *bits |= mask;
            }
        }
    }

    /// Takes `local` out.
    pub(super) fn remove(&mut self, local: LocalId) {
        if let Some((word, mask)) = Self::bit(local)
            && let Some(bits) = self.0.get_mut(word)
        {
            *bits &= !mask;
        }
    }

    /// Adds the locals of `other` that are not in `removed`. Returns whether
    /// any was new.
    fn extend_without(&mut self, other: &Self, removed: &Self) -> bool {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        let mut grew = false;
        for (index, (bits, added)) in self.0.iter_mut().zip(&other.0).enumerate() {
            let kept = added & !removed.0.get(index).copied().unwrap_or(0);
            grew |= kept & !*bits != 0;
            *bits |= kept;
        }
        grew
    }
}

/// The locals live on entry to every block of a body.
pub(super) struct Liveness {
    /// Position of each block in `entries`.
    index_of: HashMap<BlockId, usize>,
    /// What is live on entry, by block position.
    entries: Vec<LocalSet>,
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
pub(super) enum Point<'a> {
    /// The statement at an index.
    Statement(usize, &'a mut Statement),
    /// The terminator.
    Terminator(&'a mut Terminator),
}

impl Liveness {
    /// Computes what is live on entry to every block of a body of
    /// `local_count` locals.
    pub(super) fn of(blocks: &[BasicBlock], local_count: usize) -> Self {
        let index_of: HashMap<BlockId, usize> = blocks
            .iter()
            .enumerate()
            .map(|(index, block)| (block.id, index))
            .collect();
        let mut entries = Vec::with_capacity(blocks.len());
        let mut exits = Vec::with_capacity(blocks.len());
        for block in blocks {
            let (read_first, ways_out) = summary(block, local_count);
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
                    if let Some(target) = index_of
                        .get(&exit.target)
                        .and_then(|target| entries.get(*target))
                    {
                        changed |= entry.extend_without(target, &exit.written);
                    }
                }
                if let Some(slot) = entries.get_mut(index) {
                    *slot = entry;
                }
            }
        }
        Self { index_of, entries }
    }

    /// Visits `block` from its end to its start, each point with what is live
    /// right after it on some way out of it.
    ///
    /// The visit may rewrite a point, but not what it reads or writes.
    pub(super) fn walk_back(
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
            for edge in yield_exits(statement) {
                self.add_entry(&edge, &mut leaving);
            }
            live.extend_without(&leaving, &LocalSet::default());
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
        if let Some(entry) = self
            .index_of
            .get(&edge.target)
            .and_then(|index| self.entries.get(*index))
        {
            let mut written = LocalSet::default();
            if let Some(local) = edge.defines {
                written.insert(local);
            }
            live.extend_without(entry, &written);
        }
    }
}

/// The locals `block` reads before it writes them, and its ways out.
fn summary(block: &BasicBlock, local_count: usize) -> (LocalSet, Vec<Exit>) {
    let mut read_first = LocalSet::new(local_count);
    let mut written = LocalSet::new(local_count);
    let mut exits = Vec::new();
    for statement in &block.statements {
        statement.read_locals(|local| {
            if !written.contains(local) {
                read_first.insert(local);
            }
        });
        for edge in yield_exits(statement) {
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

/// Where `statement` can leave its block, and what each way out binds: a
/// generator's `yield` through its catch or finally continuation
/// (`gen.throw()`, `gen.return()`). Its destination is not written on them.
fn yield_exits(statement: &Statement) -> Vec<Edge> {
    let Some(Rvalue::GeneratorYield {
        unwind, cleanup, ..
    }) = statement.value()
    else {
        return Vec::new();
    };
    let handler = unwind.iter().map(|handler| Edge {
        target: handler.catch_block,
        defines: handler.exception_local,
    });
    let finally = cleanup
        .iter()
        .flat_map(|finally| [finally.block, finally.after])
        .map(|target| Edge {
            target,
            defines: None,
        });
    handler.chain(finally).collect()
}

/// The locals only the body's own statements read and write: not one of
/// `captures`, whose storage outlives a call, and not the source of a capture
/// of a closure made in the body, which the closure reads whenever it runs.
pub(super) fn private_locals(
    blocks: &[BasicBlock],
    local_count: usize,
    captures: &[LocalId],
) -> LocalSet {
    let mut private = LocalSet::new(local_count);
    for index in 0..local_count {
        if let Ok(id) = u32::try_from(index) {
            private.insert(LocalId(id));
        }
    }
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
