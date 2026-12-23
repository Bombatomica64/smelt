//! Move-on-last-use optimization.
//!
//! Source languages (TypeScript / Python) have reference semantics and a
//! garbage collector, so HIR-to-MIR lowering reads every value through
//! [`Operand::Copy`], which codegen turns into a defensive `.clone()`. A human
//! porting the same code to Rust would instead *move* a value at its final use.
//! This pass performs that transformation: it rewrites
//! `Operand::Copy(Place::Local(x))` into `Operand::Move` wherever `x` is
//! provably dead immediately afterwards.
//!
//! The Rust compiler cannot recover this for us — once codegen has emitted a
//! `.clone()`, the allocation is committed. Performing the move here removes
//! real `String`/`Vec`/struct allocations and, as a side effect, clears the
//! no-op clones on `Copy` types that would otherwise be clippy noise.
//!
//! # Correctness
//!
//! A use of local `x` is rewritten to a move only when every guard holds:
//!
//! * The operand is a bare [`Place::Local`]. Moving out of a `Field` or `Index`
//!   place is rejected by Rust (`cannot move out of ...`), so those keep their
//!   `Copy`.
//! * `x` is dead in the live-out set at that program point (real backward
//!   liveness over the CFG, so loop back-edges keep loop-carried values alive).
//! * `x` is read exactly once in the containing statement/terminator. This
//!   sidesteps within-statement use ordering (e.g. `x + x`) conservatively.
//! * `x` is convertible: not captured by any closure (a by-reference capture
//!   keeps the local live past its textual use). A parameter is convertible
//!   like any local: whether its Rust binding is the value or a borrow of it
//!   (`&self`, `&T`, `&mut T`) is the emitter's ABI decision, and the emitter
//!   copies a move out of a borrowed binding.
//!   In a closure body, a capture target is not convertible either: it is the
//!   closure's environment, which outlives one call (the next call reads it
//!   again), so no read of it inside one call is ever its last.
//!
//! Function bodies and closure bodies run the same analysis: a closure body is
//! an ordinary CFG whose locals are fresh per call, except its captures.
//!
//! These guards are intentionally conservative; later passes relax them.

use std::collections::{HashMap, HashSet};

use crate::{BasicBlock, LocalDecl, LocalId, Mir, Operand, Place, Rvalue, Statement, Terminator};

use super::Pass;
use super::shared_locals::SharedLocals;

/// Rewrites the last `Copy` use of an owned local into a `Move`.
#[derive(Debug, Default)]
pub struct MoveOnLastUse;

impl Pass for MoveOnLastUse {
    /// Applies the pass to `mir`, returning true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        let facts = SharedLocals::of(mir);
        let empty = HashSet::new();
        let mut changed = false;
        for function in &mut mir.functions {
            changed |= run_body(&function.locals, &mut function.blocks, &empty);
        }
        for (index, closure) in mir.closures.iter_mut().enumerate() {
            let shared = facts.of_closure(index).unwrap_or(&empty);
            changed |= run_body(&closure.locals, &mut closure.blocks, shared);
        }
        changed
    }
}

/// Apply move-on-last-use to one function or closure body. `shared` are the
/// body's locals whose storage outlives the body (a closure's captures): they
/// never move. Returns true if modified.
fn run_body(locals: &[LocalDecl], blocks: &mut [BasicBlock], shared: &HashSet<LocalId>) -> bool {
    let convertible = convertible_locals(locals, blocks, shared);
    if convertible.is_empty() {
        return false;
    }

    let index_of = block_positions(blocks);
    let live_in = compute_block_live_in(blocks, &index_of);
    let lookup = LiveIn {
        index_of: &index_of,
        sets: &live_in,
    };

    let mut changed = false;
    for block in blocks.iter_mut() {
        let live_after = block_program_point_liveness(block, &lookup, true);
        changed |= rewrite_block(block, &live_after, &convertible);
    }
    changed
}

/// Live-after sets of a block's statements, recorded in reverse order.
type ProgramPoints = Vec<HashSet<LocalId>>;

/// Per-program-point live-after sets within a single block.
struct BlockLiveness {
    /// Live locals immediately after statement `i` executes, on every path
    /// that leaves it (a `yield`'s catch and finally continuations included).
    after_statement: Vec<HashSet<LocalId>>,
    /// Live locals immediately after the terminator, on every edge out of it.
    after_terminator: HashSet<LocalId>,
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

/// The locals live after each statement of a body, by backward liveness over
/// its CFG. A closure's capture operands count as reads.
pub(super) struct LivePoints {
    /// By block position, then statement position.
    after: Vec<ProgramPoints>,
}

impl LivePoints {
    /// Computes the liveness of the body made of `blocks`.
    pub(super) fn of(blocks: &[BasicBlock]) -> Self {
        let index_of = block_positions(blocks);
        let live_in = compute_block_live_in(blocks, &index_of);
        let lookup = LiveIn {
            index_of: &index_of,
            sets: &live_in,
        };
        Self {
            after: blocks
                .iter()
                .map(|block| block_program_point_liveness(block, &lookup, true).after_statement)
                .collect(),
        }
    }

    /// Whether some path reads `local` after statement `index` of block
    /// `position` before assigning it. A point the body does not have is live.
    pub(super) fn is_live_after(&self, position: usize, index: usize, local: LocalId) -> bool {
        self.after
            .get(position)
            .and_then(|points| points.get(index))
            .is_none_or(|live| live.contains(&local))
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

/// Rewrite convertible operands of a block in place. Returns true if modified.
fn rewrite_block(
    block: &mut BasicBlock,
    live: &BlockLiveness,
    convertible: &HashSet<LocalId>,
) -> bool {
    let mut changed = false;

    for (stmt, live_after) in block.statements.iter_mut().zip(&live.after_statement) {
        let counts = statement_read_counts(stmt);
        if let Some(value) = stmt.value_mut() {
            value.reads_mut(|operand| {
                changed |= try_convert(operand, live_after, &counts, convertible);
            });
        }
    }

    if let Some(terminator) = &mut block.terminator {
        let counts = terminator_read_counts(terminator);
        changed |= rewrite_terminator(terminator, &live.after_terminator, &counts, convertible);
    }

    changed
}

/// Convert a single operand to a move when all guards hold. Returns true if modified.
fn try_convert(
    operand: &mut Operand,
    live_after: &HashSet<LocalId>,
    read_counts: &HashMap<LocalId, usize>,
    convertible: &HashSet<LocalId>,
) -> bool {
    let Operand::Copy(Place::Local(local)) = operand else {
        return false;
    };
    let target = *local;
    if convertible.contains(&target)
        && read_counts.get(&target).copied() == Some(1)
        && !live_after.contains(&target)
    {
        *operand = Operand::Move(Place::Local(target));
        return true;
    }
    false
}

/// Rewrite the operands directly held by a terminator. Returns true if modified.
///
/// `Switch`/`Match` scrutinees can move on last use: the Rust emitter's
/// structured-loop reconstruction accepts both `switch copy %local` and
/// `switch move %local` headers, and re-emits the condition via an explicit
/// `Copy` when generating the loop.
fn rewrite_terminator(
    terminator: &mut Terminator,
    live_after: &HashSet<LocalId>,
    read_counts: &HashMap<LocalId, usize>,
    convertible: &HashSet<LocalId>,
) -> bool {
    let mut changed = false;
    terminator.reads_mut(|operand| {
        changed |= try_convert(operand, live_after, read_counts, convertible);
    });
    changed
}

/// Locals eligible for move conversion in this function.
///
/// Excludes the body's `shared` locals and any closure capture source — see the module docs for why each guard is required.
fn convertible_locals(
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

/// Count reads of each local within a statement.
fn statement_read_counts(stmt: &Statement) -> HashMap<LocalId, usize> {
    let mut reads = Vec::new();
    stmt.read_locals(|local| reads.push(local));
    count(reads)
}

/// Count reads of each local within a terminator.
fn terminator_read_counts(terminator: &Terminator) -> HashMap<LocalId, usize> {
    let mut reads = Vec::new();
    terminator.read_locals(|local| reads.push(local));
    count(reads)
}

/// Build an occurrence histogram from a list of locals.
fn count(reads: Vec<LocalId>) -> HashMap<LocalId, usize> {
    let mut counts = HashMap::new();
    for local in reads {
        let entry = counts.entry(local).or_insert(0usize);
        *entry = entry.saturating_add(1);
    }
    counts
}

/// Build a [`LocalId`] from a positional index.
fn local_id(index: usize) -> LocalId {
    LocalId(u32::try_from(index).unwrap_or(u32::MAX))
}
