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

use crate::{BasicBlock, LocalDecl, LocalId, Mir, Operand, Place, Statement, Terminator};

use super::Pass;
use super::liveness::{BlockLiveness, Liveness, private_locals};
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
    let convertible = private_locals(locals, blocks, shared);
    if convertible.is_empty() {
        return false;
    }

    let liveness = Liveness::of(blocks);
    let mut changed = false;
    for block in blocks.iter_mut() {
        let live_after = liveness.of_block(block);
        changed |= rewrite_block(block, &live_after, &convertible);
    }
    changed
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
