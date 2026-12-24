//! Which blocks of a body run at all, and removing the ones that cannot.
//!
//! A block is reachable when an edge leads to it from the body's entry: a
//! terminator edge, or a generator-command edge out of a `yield` (see
//! [`crate::definite_assignment`]). Lowering leaves unreachable blocks behind,
//! and a pass that settles a branch can strand one; [`remove_unreachable_blocks`]
//! runs after lowering and after every optimization pass, so the validator can
//! check every block it is given and the emitter is never handed one that reads
//! locals no path assigned.

use std::collections::{HashMap, HashSet};

use crate::flow_graph::{blocks_into, successors_with_yields};
use crate::{BasicBlock, BlockId, Constant, Mir, Operand, Rvalue, Terminator};

/// Every block reachable from `entry`: through terminator edges and through
/// the generator-command edges of a `yield` (see the module docs).
#[must_use]
pub fn reachable_blocks(blocks: &[BasicBlock], entry: BlockId) -> HashSet<BlockId> {
    let reached = reached_avoiding(blocks, entry, None);
    let live = blocks.iter().zip(reached);
    live.filter_map(|(block, is_reached)| is_reached.then_some(block.id))
        .collect()
}

/// Whether each block is reachable from `entry` over the paths that never enter
/// `avoided`; `entry` itself always is.
fn reached_avoiding(blocks: &[BasicBlock], entry: BlockId, avoided: Option<BlockId>) -> Vec<bool> {
    let mut reached = vec![false; blocks.len()];
    let mut pending = Vec::new();
    let mut enter = |target: BlockId, pending: &mut Vec<BlockId>| {
        if let Some(seen) = reached.get_mut(target.index())
            && !*seen
        {
            *seen = true;
            pending.push(target);
        }
    };
    enter(entry, &mut pending);
    while let Some(id) = pending.pop() {
        for target in blocks
            .get(id.index())
            .map_or_default(successors_with_yields)
        {
            if Some(target) != avoided {
                enter(target, &mut pending);
            }
        }
    }
    reached
}

/// Replaces every branch on a literal by a jump to the arm it takes, in every
/// body.
///
/// The frontend decides many tests from types (`typeof f !== "function"` on a
/// function parameter) and hands lowering the literal. The arm not taken never
/// runs, so nothing it does may shape the program: a `throw` only it reaches
/// must not make its function fallible, which is why this runs before the
/// throwing analysis and not only among the optimization passes.
///
/// The exit test of an infinite loop stays; see [`settle_switch`].
pub(crate) fn settle_literal_branches(mir: &mut Mir) {
    for body in mir.bodies_mut() {
        settle_body(body.blocks, body.entry, |_, cond| match cond {
            Operand::Const(Constant::Bool(value)) => Some(*value),
            Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => None,
        });
    }
}

/// Settles every branch of one body whose condition `truth` decides, until none
/// is left: settling one branch can cut a loop's back edge, and the loop's own
/// exit test is then an ordinary branch. Returns whether anything changed.
pub(crate) fn settle_body(
    blocks: &mut [BasicBlock],
    entry: BlockId,
    truth: impl Fn(BlockId, &Operand) -> Option<bool>,
) -> bool {
    let mut decided: Vec<(BlockId, bool)> = blocks
        .iter()
        .filter_map(|block| match &block.terminator {
            Some(Terminator::Switch { cond, .. }) => Some((block.id, truth(block.id, cond)?)),
            _ => None,
        })
        .collect();
    let mut changed = false;
    loop {
        let before = decided.len();
        decided.retain(|&(at, holds)| !settle_switch(blocks, entry, at, holds));
        if decided.len() == before {
            return changed;
        }
        changed = true;
    }
}

/// Replaces the branch that ends block `at`, whose condition always is `holds`,
/// by a jump to the arm it takes. Returns whether it did.
///
/// It does not when the branch is the exit test of an infinite loop: `at` heads
/// a loop, the arm taken stays in it and the other leaves it. That is how MIR
/// spells `while (true)`, and the emitter rebuilds the loop, and where its
/// `break`s go, from that branch.
fn settle_switch(blocks: &mut [BasicBlock], entry: BlockId, at: BlockId, holds: bool) -> bool {
    let Some(Terminator::Switch {
        then_block,
        else_block,
        ..
    }) = blocks
        .get(at.index())
        .and_then(|block| block.terminator.as_ref())
    else {
        return false;
    };
    let (taken, dropped) = if holds {
        (*then_block, *else_block)
    } else {
        (*else_block, *then_block)
    };
    let latches = latches_of(blocks, entry, at);
    let repeats = |arm: BlockId| {
        arm == at || {
            let reached = reached_avoiding(blocks, arm, Some(at));
            latches
                .iter()
                .any(|latch| reached.get(latch.index()) == Some(&true))
        }
    };
    if !latches.is_empty() && repeats(taken) && !repeats(dropped) {
        return false;
    }
    if let Some(block) = blocks.get_mut(at.index()) {
        block.terminator = Some(Terminator::Goto(taken));
    }
    true
}

/// The blocks that jump back to `header` from inside a loop it heads: its
/// reachable predecessors that no path reaches without passing it.
fn latches_of(blocks: &[BasicBlock], entry: BlockId, header: BlockId) -> HashSet<BlockId> {
    let reached = reached_avoiding(blocks, entry, None);
    let around = if header == entry {
        Vec::new()
    } else {
        reached_avoiding(blocks, entry, Some(header))
    };
    let holds = |flags: &[bool], block: BlockId| flags.get(block.index()) == Some(&true);
    blocks_into(blocks, header)
        .map(|block| block.id)
        .filter(|block| holds(&reached, *block) && !holds(&around, *block))
        .collect()
}

/// Removes every block no edge reaches from its body's entry, renumbering the
/// rest.
///
/// Lowering leaves such blocks behind (the copy of a `finally` after a jump
/// that always leaves, the join after two returning branches), and they read
/// temporaries assigned only on paths that do not exist. Removing them is what
/// lets the validator check every block it is given: after this pass a block
/// no edge reaches is a bug, not a leftover. The edges are the ones the
/// definite-assignment analysis follows, a `yield`'s generator-command edges
/// included, so a block only a generator command reaches is kept.
pub fn remove_unreachable_blocks(mir: &mut Mir) {
    for function in &mut mir.functions {
        remove_unreachable(&mut function.blocks, &mut function.entry);
    }
    for closure in &mut mir.closures {
        remove_unreachable(&mut closure.blocks, &mut closure.entry);
    }
}

/// [`remove_unreachable_blocks`] for one body's blocks and entry.
fn remove_unreachable(blocks: &mut Vec<BasicBlock>, entry: &mut BlockId) {
    let reached = reached_avoiding(blocks, *entry, None);
    if !reached.contains(&false) {
        return;
    }
    let mut renumbered: HashMap<BlockId, BlockId> = HashMap::new();
    let mut kept: Vec<BasicBlock> = Vec::with_capacity(blocks.len());
    for (block, is_reached) in std::mem::take(blocks).into_iter().zip(reached) {
        if !is_reached {
            continue;
        }
        let new_id = BlockId(u32::try_from(kept.len()).unwrap_or(u32::MAX));
        renumbered.insert(block.id, new_id);
        kept.push(block);
    }
    let map = |block: &mut BlockId| {
        if let Some(new_id) = renumbered.get(block) {
            *block = *new_id;
        }
    };
    for block in &mut kept {
        map(&mut block.id);
        for statement in &mut block.statements {
            if let Some(Rvalue::GeneratorYield {
                unwind, cleanup, ..
            }) = statement.value_mut()
            {
                if let Some(handler) = unwind {
                    map(&mut handler.catch_block);
                }
                if let Some(finally) = cleanup {
                    map(&mut finally.block);
                    map(&mut finally.after);
                }
            }
        }
        if let Some(terminator) = &mut block.terminator {
            remap_terminator(terminator, &map);
        }
    }
    map(entry);
    *blocks = kept;
}

/// Rewrites one block reference to its renumbered id.
type BlockMap<'m> = dyn Fn(&mut BlockId) + 'm;

/// Rewrites every block a terminator names through `map`.
fn remap_terminator(terminator: &mut Terminator, map: &BlockMap<'_>) {
    match terminator {
        Terminator::Goto(target) => map(target),
        Terminator::Call { target, unwind, .. } | Terminator::Await { target, unwind, .. } => {
            map(target);
            if let Some(handler) = unwind {
                map(&mut handler.catch_block);
            }
        }
        Terminator::Switch {
            then_block,
            else_block,
            ..
        } => {
            map(then_block);
            map(else_block);
        }
        Terminator::Match { arms, default, .. } => {
            for arm in arms {
                map(&mut arm.target);
            }
            if let Some(fallback) = default {
                map(fallback);
            }
        }
        Terminator::Return(_) | Terminator::Throw(_) => {}
    }
}
