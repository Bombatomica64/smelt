//! Which locals a body can still read after each of its statements.
//!
//! Backward liveness over the control-flow graph, through every edge a block
//! has: a loop's back edge, a call's unwind edge, and the catch and finally
//! continuations of a `yield`, which no terminator spells. A local a closure
//! captures is outside it; [`private_locals`] leaves those out.

use std::collections::{HashMap, HashSet};

use crate::{BasicBlock, LocalDecl, LocalId, Rvalue, Statement};

/// The live-in set of every block of a body.
pub(super) struct Liveness {
    /// Position of each block in `sets`.
    index_of: HashMap<crate::BlockId, usize>,
    /// Live-in set by block position.
    sets: Vec<HashSet<LocalId>>,
}

impl Liveness {
    /// Computes the live-in set of every block.
    pub(super) fn of(blocks: &[BasicBlock]) -> Self {
        let index_of = block_positions(blocks);
        let sets = compute_block_live_in(blocks, &index_of);
        Self { index_of, sets }
    }

    /// The live sets inside `block`, which has not changed since [`Self::of`].
    pub(super) fn of_block(&self, block: &BasicBlock) -> BlockLiveness {
        let lookup = LiveIn {
            index_of: &self.index_of,
            sets: &self.sets,
        };
        block_program_point_liveness(block, &lookup, true)
    }
}

/// Live-after sets of a block's statements, recorded in reverse order.
type ProgramPoints = Vec<HashSet<LocalId>>;

/// Per-program-point live-after sets within a single block.
pub(super) struct BlockLiveness {
    /// Live locals immediately after statement `i` executes, on every path
    /// that leaves it (a `yield`'s catch and finally continuations included).
    pub(super) after_statement: Vec<HashSet<LocalId>>,
    /// Live locals immediately after the terminator, on every edge out of it.
    pub(super) after_terminator: HashSet<LocalId>,
    /// Live locals on entry to the block.
    entry: HashSet<LocalId>,
}

/// The live-in set of every block of a body, by [`crate::BlockId`].
struct LiveIn<'a> {
    /// Position of each block in `sets`.
    index_of: &'a HashMap<crate::BlockId, usize>,
    /// Live-in set by block position.
    sets: &'a [HashSet<LocalId>],
}

/// Each block's position in `blocks`, by id.
fn block_positions(blocks: &[BasicBlock]) -> HashMap<crate::BlockId, usize> {
    blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.id, index))
        .collect()
}

impl LiveIn<'_> {
    /// Add the live-in set of `block` to `live`, less `defined` (what the edge
    /// into it writes before the block runs).
    fn add(&self, block: crate::BlockId, defined: Option<LocalId>, live: &mut HashSet<LocalId>) {
        if let Some(set) = self
            .index_of
            .get(&block)
            .and_then(|&index| self.sets.get(index))
        {
            live.extend(set.iter().copied().filter(|local| Some(*local) != defined));
        }
    }
}

/// Compute the block's live-in set and, when `record`, the live-after sets of
/// every statement and of the terminator.
fn block_program_point_liveness(
    block: &BasicBlock,
    live_in: &LiveIn<'_>,
    record: bool,
) -> BlockLiveness {
    let mut after_terminator = HashSet::new();
    if let Some(terminator) = &block.terminator {
        // Per edge: a call's `dest` is written only on its normal edge, so the
        // unwind edge keeps the OLD value of `dest` live (`x = f(x)` in a `try`
        // whose `catch` reads `x` must not move `x` into the call).
        for edge in terminator.edges() {
            live_in.add(edge.target, edge.defines, &mut after_terminator);
        }
    }

    let mut live = after_terminator.clone();
    if let Some(terminator) = &block.terminator {
        terminator.read_locals(|local| {
            live.insert(local);
        });
    }

    let mut after_statement = Vec::with_capacity(block.statements.len());
    for stmt in block.statements.iter().rev() {
        apply_statement_transfer(
            stmt,
            live_in,
            &mut live,
            record.then_some(&mut after_statement),
        );
    }
    after_statement.reverse();

    BlockLiveness {
        after_statement,
        after_terminator,
        entry: live,
    }
}

/// Transfer `live` backward across one statement and record the statement's
/// live-after set in `after`.
///
/// A generator `yield` can also leave through its catch or finally
/// continuation (`gen.throw()`, `gen.return()`), edges no terminator spells:
/// whatever those blocks read is live after the yield too, and the yield's
/// destination is not written on them.
fn apply_statement_transfer(
    stmt: &Statement,
    live_in: &LiveIn<'_>,
    live: &mut HashSet<LocalId>,
    record: Option<&mut ProgramPoints>,
) {
    let mut exceptional = HashSet::new();
    if let Some(Rvalue::GeneratorYield {
        unwind, cleanup, ..
    }) = stmt.value()
    {
        if let Some(handler) = unwind {
            live_in.add(
                handler.catch_block,
                handler.exception_local,
                &mut exceptional,
            );
        }
        if let Some(finally) = cleanup {
            live_in.add(finally.block, None, &mut exceptional);
            live_in.add(finally.after, None, &mut exceptional);
        }
    }
    live.extend(exceptional.iter().copied());
    if let Some(points) = record {
        points.push(live.clone());
    }
    if let Some(def) = stmt.defs()
        && !exceptional.contains(&def)
    {
        live.remove(&def);
    }
    stmt.read_locals(|local| {
        live.insert(local);
    });
}

/// Whole-body backward liveness producing a live-in set per block.
fn compute_block_live_in(
    blocks: &[BasicBlock],
    index_of: &HashMap<crate::BlockId, usize>,
) -> Vec<HashSet<LocalId>> {
    let mut live_in = vec![HashSet::new(); blocks.len()];
    let mut changed = true;
    while changed {
        changed = false;
        for (index, block) in blocks.iter().enumerate().rev() {
            let lookup = LiveIn {
                index_of,
                sets: &live_in,
            };
            let entry = block_program_point_liveness(block, &lookup, false).entry;
            if live_in.get(index) != Some(&entry) {
                if let Some(slot) = live_in.get_mut(index) {
                    *slot = entry;
                }
                changed = true;
            }
        }
    }
    live_in
}

/// The locals only the body's own statements read and write: not one of its
/// `shared` locals, and not the source of a closure's capture, which the closure
/// reads whenever it runs.
pub(super) fn private_locals(
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    shared: &HashSet<LocalId>,
) -> HashSet<LocalId> {
    let mut excluded = shared.clone();

    for block in blocks {
        for stmt in &block.statements {
            if let Some(Rvalue::Closure { captures, .. }) = stmt.value() {
                for capture in captures {
                    capture.read_locals(&mut |local| {
                        excluded.insert(local);
                    });
                }
            }
        }
    }

    (0..locals.len())
        .map(local_id)
        .filter(|id| !excluded.contains(id))
        .collect()
}

/// Build a [`LocalId`] from a positional index.
fn local_id(index: usize) -> LocalId {
    LocalId(u32::try_from(index).unwrap_or(u32::MAX))
}
