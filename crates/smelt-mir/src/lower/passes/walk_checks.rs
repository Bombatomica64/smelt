//! Size checks of the loops over a Python `dict` or `set`.
//!
//! `CPython` raises `RuntimeError` at the step after the one that changed the
//! size of the collection a loop runs over. Lowering makes every step of such a
//! loop a [`Rvalue::CheckedCollectionNext`], which can throw, so a function with
//! one returns a `Result`. Most loops cannot resize what they walk
//! (`for k, v in d.items(): total += v`), and their check cannot fail: this pass
//! turns it into the plain [`Rvalue::CollectionNext`].
//!
//! Which loops may is [`crate::list_borrow`]'s question: it follows the calls and
//! callbacks of the loop and the collections they are handed.

use std::collections::{HashMap, HashSet};

use crate::list_borrow::{CollectionStep, collection_walks_that_write};
use crate::{
    BasicBlock, BlockId, BodyKey, BodyOwner, Callee, LocalId, Mir, Place, Rvalue, Statement,
    Terminator,
};

/// Drops the size check of every walk whose loop cannot resize the collection
/// it walks (see the module docs).
pub(in crate::lower) fn drop_settled_walk_checks(mir: &mut Mir) {
    let steps: Vec<(CollectionStep, Step)> = mir
        .bodies()
        .flat_map(|body| {
            let key = match body.owner {
                BodyOwner::Function(id) => BodyKey::Function(id),
                BodyOwner::Closure(id) => BodyKey::Closure(id),
            };
            body.blocks
                .iter()
                .enumerate()
                .filter_map(move |(latch, block)| {
                    let step = checked_step(block)?;
                    let around = CollectionStep {
                        body: key,
                        collection: step.collection,
                        blocks: loop_blocks(body.blocks, latch, step.target),
                    };
                    Some((around, step))
                })
        })
        .collect();
    if steps.is_empty() {
        return;
    }
    let loops: Vec<&CollectionStep> = steps.iter().map(|(around, _)| around).collect();
    let writes = collection_walks_that_write(mir, &loops);
    for ((around, step), written) in steps.iter().zip(writes) {
        if written {
            continue;
        }
        let blocks = match around.body {
            BodyKey::Function(id) => mir
                .functions
                .iter_mut()
                .find(|function| function.id == id)
                .map(|function| &mut function.blocks),
            BodyKey::Closure(id) => mir
                .closures
                .iter_mut()
                .find(|closure| closure.id == id)
                .map(|closure| &mut closure.blocks),
        };
        if let Some(found) = blocks {
            drop_check(found, step);
        }
    }
}

/// One checked step of a walk.
struct Step {
    /// The collection walked.
    collection: LocalId,
    /// The locals only the check reads: the size at the start and the count.
    counts: [Option<LocalId>; 2],
    /// The block the step continues in.
    target: BlockId,
}

/// The checked step that ends `block`, if one does.
fn checked_step(block: &BasicBlock) -> Option<Step> {
    let Some(Terminator::Call {
        callee: Callee::Op(value, _),
        target,
        ..
    }) = &block.terminator
    else {
        return None;
    };
    let Rvalue::CheckedCollectionNext {
        collection,
        size,
        seen,
        ..
    } = value.as_ref()
    else {
        return None;
    };
    Some(Step {
        collection: collection.local()?,
        counts: [size.local(), seen.local()],
        target: *target,
    })
}

/// The blocks of the loop a step belongs to, by index: those that reach the
/// step's block without passing through the loop's header, and the header. The
/// header is where the block after the step jumps.
fn loop_blocks(blocks: &[BasicBlock], latch: usize, target: BlockId) -> HashSet<usize> {
    let index = |id: BlockId| usize::try_from(id.0).ok();
    let header = index(target)
        .and_then(|at| blocks.get(at))
        .and_then(|block| match block.terminator {
            Some(Terminator::Goto(header)) => index(header),
            _ => None,
        });
    let mut predecessors: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, block) in blocks.iter().enumerate() {
        for successor in block.terminator.iter().flat_map(Terminator::successors) {
            if let Some(to) = index(successor) {
                predecessors.entry(to).or_default().push(from);
            }
        }
    }
    let mut members: HashSet<usize> = header.into_iter().collect();
    let mut pending = vec![latch];
    while let Some(block) = pending.pop() {
        if members.insert(block) {
            pending.extend(predecessors.get(&block).into_iter().flatten());
        }
    }
    members
}

/// Turns the checked `step` into a plain one, and removes the counts it read.
fn drop_check(blocks: &mut [BasicBlock], step: &Step) {
    for block in blocks {
        block.statements.retain(|statement| {
            let written = if let Statement::AssignPlace {
                place: Place::Local(local),
                ..
            } = statement
            {
                Some(*local)
            } else {
                statement.defs()
            };
            written.is_none_or(|local| !step.counts.contains(&Some(local)))
        });
        if checked_step(block).is_none_or(|found| found.counts != step.counts) {
            continue;
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            target,
            ..
        }) = block.terminator.take()
            && let Rvalue::CheckedCollectionNext {
                set,
                collection,
                after,
                ..
            } = *value
        {
            block.statements.push(Statement::Assign {
                dest,
                value: Rvalue::CollectionNext {
                    set,
                    collection,
                    after: Some(after),
                },
            });
            block.terminator = Some(Terminator::Goto(target));
        }
    }
}
