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
//! A `for...in` lists the keys first and then visits those still there. The test
//! before each iteration ([`Rvalue::EnumeratedKeyKept`]) stays only where the
//! loop may delete a property ([`settle_enumerations`]).
//!
//! Which loops write is [`crate::list_borrow`]'s question: it follows the calls and
//! callbacks of the loop and the collections they are handed.

use std::collections::{HashMap, HashSet};

use crate::list_borrow::{CollectionStep, collection_walks_that_write, enumerations_that_delete};
use crate::{
    BasicBlock, BlockId, BodyKey, BodyOwner, Callee, LocalId, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// Drops the size check and the positions of every walk whose loop cannot write
/// the collection it walks (see the module docs).
pub(in crate::lower) fn settle_unwritten_walks(mir: &mut Mir) {
    let types = &mir.types;
    let walks: Vec<(CollectionStep, Walk)> = mir
        .bodies()
        .flat_map(|body| {
            let key = body_key(body.owner);
            body.blocks
                .iter()
                .enumerate()
                .filter_map(move |(latch, block)| {
                    let walk = walk_stepped_in(block)?;
                    // A view of a dictionary is written through the dictionary,
                    // which another name holds.
                    let walked = body.locals.get(usize::try_from(walk.collection.0).ok()?)?;
                    if matches!(types.get(walked.ty), Some(smelt_hir::Type::Class { .. })) {
                        return None;
                    }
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
        if let Some(found) = blocks_of(mir, around.body) {
            if let Some(counts) = walk.counts {
                drop_check(found, counts);
            }
            walk_the_storage(found, walk);
        }
    }
}

/// Drops the test of whether a key is still there from every `for...in` whose
/// loop cannot delete a property of the object (see the module docs).
pub(in crate::lower) fn settle_enumerations(mir: &mut Mir) {
    let tests: Vec<(CollectionStep, KeyTest)> = mir
        .bodies()
        .flat_map(|body| {
            let key = body_key(body.owner);
            body.blocks
                .iter()
                .enumerate()
                .filter_map(move |(at, block)| {
                    let test = key_test(at, block)?;
                    let around = CollectionStep {
                        body: key,
                        collection: test.object,
                        blocks: loop_around(body.blocks, at)?,
                    };
                    Some((around, test))
                })
        })
        .collect();
    if tests.is_empty() {
        return;
    }
    let loops: Vec<&CollectionStep> = tests.iter().map(|(around, _)| around).collect();
    let deletes = enumerations_that_delete(mir, &loops);
    for ((around, test), deleted) in tests.iter().zip(deletes) {
        if deleted {
            continue;
        }
        let Some(blocks) = blocks_of(mir, around.body) else {
            continue;
        };
        if let Some(count) = test.since {
            for block in &mut *blocks {
                block
                    .statements
                    .retain(|statement| statement.defs() != Some(count));
            }
        }
        if let Some(block) = blocks.get_mut(test.block)
            && let Some(Terminator::Switch { then_block, .. }) = block.terminator
        {
            block.statements.retain(|statement| {
                let view = statement
                    .defs()
                    .is_some_and(|def| test.views.contains(&def));
                !view && enumerated_object(statement).is_none()
            });
            block.terminator = Some(Terminator::Goto(then_block));
        }
    }
}

/// The test of whether a `for...in`'s key is still there.
struct KeyTest {
    /// The block that makes it, by index.
    block: usize,
    /// The object the loop lists the keys of.
    object: LocalId,
    /// The conversions of the object, made for the test alone.
    views: Vec<LocalId>,
    /// The object's removals when the loop began, counted for the test alone.
    since: Option<LocalId>,
}

/// The key test `block`, the one at index `at`, makes, if it makes one of an object that conversions
/// lead back to.
fn key_test(at: usize, block: &BasicBlock) -> Option<KeyTest> {
    let mut object = block.statements.iter().find_map(enumerated_object)?;
    let mut views = Vec::new();
    while let Some(made) = block
        .statements
        .iter()
        .find(|statement| statement.defs() == Some(object))
    {
        let mut read = Vec::new();
        made.value()?.reads(|operand| read.push(operand.local()));
        let &[Some(source)] = read.as_slice() else {
            return None;
        };
        views.push(object);
        object = source;
    }
    let since = block.statements.iter().find_map(|statement| {
        let Rvalue::EnumeratedKeyKept { since, .. } = statement.value()? else {
            return None;
        };
        since.as_ref()?.local()
    });
    Some(KeyTest {
        block: at,
        object,
        views,
        since,
    })
}

/// What `statement` looks a key up in, if it is a `for...in`'s test.
fn enumerated_object(statement: &Statement) -> Option<LocalId> {
    let Rvalue::EnumeratedKeyKept { object, .. } = statement.value()? else {
        return None;
    };
    object.local()
}

/// The key of the body `owner` owns.
const fn body_key(owner: BodyOwner) -> BodyKey {
    match owner {
        BodyOwner::Function(id) => BodyKey::Function(id),
        BodyOwner::Closure(id) => BodyKey::Closure(id),
    }
}

/// The blocks of the body `key` names.
fn blocks_of(mir: &mut Mir, key: BodyKey) -> Option<&mut Vec<BasicBlock>> {
    match key {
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
    Some(blocks_between(&predecessors(blocks), header, vec![latch]))
}

/// The blocks of the loop whose iteration starts at block `at`, by index. The
/// header is the nearest block above that is entered from more than one place;
/// `None` where that is no loop around `at`.
fn loop_around(blocks: &[BasicBlock], at: usize) -> Option<HashSet<usize>> {
    let entered = predecessors(blocks);
    let mut header = at;
    let latches = loop {
        match entered.get(&header)?.as_slice() {
            [above] => header = *above,
            all => break all,
        }
        if header == at {
            return None;
        }
    };
    // Every block an iteration may reach before the header is entered again.
    let mut reached = HashSet::from([header]);
    let mut pending = vec![at];
    while let Some(block) = pending.pop() {
        if reached.insert(block) {
            let next = blocks.get(block)?.terminator.iter();
            pending.extend(next.flat_map(Terminator::successors).filter_map(index_of));
        }
    }
    let back: Vec<usize> = latches
        .iter()
        .copied()
        .filter(|latch| reached.contains(latch))
        .collect();
    let around = blocks_between(&entered, header, back);
    around.contains(&at).then_some(around)
}

/// The blocks that go to each block, by index.
fn predecessors(blocks: &[BasicBlock]) -> HashMap<usize, Vec<usize>> {
    let mut entered: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, block) in blocks.iter().enumerate() {
        for successor in block.terminator.iter().flat_map(Terminator::successors) {
            if let Some(to) = index_of(successor) {
                entered.entry(to).or_default().push(from);
            }
        }
    }
    entered
}

/// The loop at `header` with the back edges from `latches`: the header, and the
/// blocks that reach a latch without passing through it.
fn blocks_between(
    entered: &HashMap<usize, Vec<usize>>,
    header: usize,
    latches: Vec<usize>,
) -> HashSet<usize> {
    let mut members = HashSet::from([header]);
    let mut pending = latches;
    while let Some(block) = pending.pop() {
        if members.insert(block) {
            pending.extend(entered.get(&block).into_iter().flatten());
        }
    }
    members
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
