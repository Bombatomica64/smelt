//! Loops over a `Map`, `Set`, record or `dict` that do not write what they walk.
//!
//! Such a loop needs less than one that does:
//!
//! - **No size check.** `CPython` raises `RuntimeError` at the step after the one
//!   that changed the size of the collection. Lowering makes every step of a loop
//!   over a Python `dict` or `set` a [`Rvalue::CheckedCollectionNext`], which can
//!   throw, so a function with one returns a `Result`. Most loops cannot resize
//!   what they walk (`for k, v in d.items(): total += v`), and their check cannot
//!   fail: this pass turns it into the plain [`Rvalue::CollectionNext`].
//! - **No positions.** A position outlives a deletion, and finding its entry asks
//!   where the entry is now. Entries stay where they are in a collection nobody
//!   writes, so the walk steps over the storage itself (`unwritten`).
//!
//! Which loops write is [`crate::list_borrow`]'s question: it follows the calls and
//! callbacks of the loop and the collections they are handed.

use std::collections::{HashMap, HashSet};

use crate::list_borrow::{CollectionStep, collection_walks_that_write};
use crate::{
    BasicBlock, BlockId, BodyKey, BodyOwner, Callee, LocalId, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// Drops the size check and the positions of every walk whose loop cannot write
/// the collection it walks (see the module docs).
pub(in crate::lower) fn settle_unwritten_walks(mir: &mut Mir) {
    let walks: Vec<(CollectionStep, Walk)> = mir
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
                    let walk = walk_stepped_in(block)?;
                    let around = CollectionStep {
                        body: key,
                        collection: walk.collection,
                        blocks: loop_blocks(body.blocks, latch, walk.at)?,
                    };
                    Some((around, walk))
                })
        })
        .collect();
    if walks.is_empty() {
        return;
    }
    let loops: Vec<&CollectionStep> = walks.iter().map(|(around, _)| around).collect();
    let writes = collection_walks_that_write(mir, &loops);
    for ((around, walk), written) in walks.iter().zip(writes) {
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
            if let Some(counts) = walk.counts {
                drop_check(found, counts);
            }
            walk_the_storage(found, walk);
        }
    }
}

/// One walk over a collection, as its step says it.
struct Walk {
    /// The collection walked.
    collection: LocalId,
    /// The local that holds the position.
    at: LocalId,
    /// Of a checked walk, the locals only the check reads: the size at the
    /// start and the count.
    counts: Option<[LocalId; 2]>,
}

/// The locals the size check that ends `block` reads, if one does.
fn check_counts(block: &BasicBlock) -> Option<[LocalId; 2]> {
    let Some(Terminator::Call {
        callee: Callee::Op(value, _),
        ..
    }) = &block.terminator
    else {
        return None;
    };
    let Rvalue::CheckedCollectionNext { size, seen, .. } = value.as_ref() else {
        return None;
    };
    Some([size.local()?, seen.local()?])
}

/// The walk that takes its step in `block`, if one does.
fn walk_stepped_in(block: &BasicBlock) -> Option<Walk> {
    if let Some(Terminator::Call {
        callee: Callee::Op(value, _),
        ..
    }) = &block.terminator
        && let Rvalue::CheckedCollectionNext {
            collection, after, ..
        } = value.as_ref()
    {
        return Some(Walk {
            collection: collection.local()?,
            at: after.local()?,
            counts: Some(check_counts(block)?),
        });
    }
    block.statements.iter().find_map(|statement| {
        let Rvalue::CollectionNext {
            collection,
            after: Some(after),
            ..
        } = statement.value()?
        else {
            return None;
        };
        Some(Walk {
            collection: collection.local()?,
            at: after.local()?,
            counts: None,
        })
    })
}

/// The blocks of the loop that walks at `at` and steps in block `latch`, by
/// index: the loop's header, and those that reach the latch without passing
/// through it. The header is where the walk asks whether it goes on.
fn loop_blocks(blocks: &[BasicBlock], latch: usize, at: LocalId) -> Option<HashSet<usize>> {
    let header = blocks.iter().position(|block| {
        block.statements.iter().any(|statement| {
            matches!(
                statement.value(),
                Some(Rvalue::WalkGoesOn { position }) if position.local() == Some(at)
            )
        })
    })?;
    let mut predecessors: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, block) in blocks.iter().enumerate() {
        for successor in block.terminator.iter().flat_map(Terminator::successors) {
            if let Some(to) = index_of(successor) {
                predecessors.entry(to).or_default().push(from);
            }
        }
    }
    let mut members = HashSet::from([header]);
    let mut pending = vec![latch];
    while let Some(block) = pending.pop() {
        if members.insert(block) {
            pending.extend(predecessors.get(&block).into_iter().flatten());
        }
    }
    Some(members)
}

/// The index of block `id`.
fn index_of(id: BlockId) -> Option<usize> {
    usize::try_from(id.0).ok()
}

/// Makes every step and read of `walk` one of the storage's own slots.
fn walk_the_storage(blocks: &mut [BasicBlock], walk: &Walk) {
    let position = |operand: &Operand| operand.local() == Some(walk.at);
    for statement in blocks.iter_mut().flat_map(|block| &mut block.statements) {
        let writes_position = matches!(
            statement,
            Statement::Assign { dest, .. }
            | Statement::AssignPlace { place: Place::Local(dest), .. } if *dest == walk.at
        );
        let value = statement.value_mut();
        // The first step, and each one after it.
        if let Some(Rvalue::CollectionNext {
            after, unwritten, ..
        }) = value
        {
            *unwritten |= writes_position || after.as_ref().is_some_and(position);
        } else if let Some(Rvalue::CollectionAt {
            index, unwritten, ..
        }) = value
        {
            *unwritten |= position(index);
        }
    }
}

/// Turns the step that checks `counts` into a plain one, and removes them.
fn drop_check(blocks: &mut [BasicBlock], counts: [LocalId; 2]) {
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
            written.is_none_or(|local| !counts.contains(&local))
        });
        if check_counts(block) != Some(counts) {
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
                    unwritten: false,
                },
            });
            block.terminator = Some(Terminator::Goto(target));
        }
    }
}
