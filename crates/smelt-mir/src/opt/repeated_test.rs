//! Asks a flag once where two branches in a row ask it.
//!
//! ```ts
//! const isFunction = typeof key === "function";
//! const left = isFunction ? key(a) : a[key];
//! const right = isFunction ? key(b) : b[key];
//! ```
//!
//! A hand port writes one `if` with both reads in each arm. The end of an arm of
//! the first test knows the answer of the second, so it goes on to that arm of it:
//!
//! ```text
//! switch %1 ? A : B;  A -> J;  B -> J;  J: switch %1 ? C : D
//! switch %1 ? A : B;  A -> C;  B -> D
//! ```
//!
//! This also separates what the two answers do with a value:
//! [`super::OwnedOnOneSide`] can only tell the arms apart where they stay apart.
//!
//! # When
//!
//! * The flag is a boolean assigned once that no closure sees, so the second test
//!   finds what the first one did: a run that comes round to the assignment again
//!   passes the first test again.
//! * The second test is all its block does, and every way into the block knows the
//!   answer, one way for each answer. The block then goes away, and two `if`s after
//!   each other are one with the longer arms.

use std::collections::HashMap;

use smelt_hir::{Type, TypeInterner};

use super::Pass;
use crate::flow_graph::liveness::private_locals;
use crate::flow_graph::{Dominators, FlowGraph};
use crate::{BasicBlock, BlockId, LocalId, LocalInit, Mir, MirBody, Terminator};

/// See the module docs.
#[derive(Debug, Default)]
pub struct RepeatedTest;

impl Pass for RepeatedTest {
    fn run(&self, mir: &mut Mir) -> bool {
        let bodies = mir.bodies();
        let found: Vec<Vec<Jump>> = bodies.map(|body| known_jumps(&mir.types, body)).collect();
        let changed = found.iter().any(|jumps| !jumps.is_empty());
        for (body, jumps) in mir.bodies_mut().zip(found) {
            for jump in jumps {
                let leaving = body.blocks.get_mut(jump.from);
                if let Some(target) = leaving
                    .and_then(|block| block.terminator.as_mut())
                    .and_then(|ending| way_to(ending, jump.over))
                {
                    *target = jump.to;
                }
            }
        }
        changed
    }
}

/// A way into a test that knows its answer.
struct Jump {
    /// The position of the block it leaves.
    from: usize,
    /// The block of the test.
    over: BlockId,
    /// Where the answer leads.
    to: BlockId,
}

/// A branch on a flag.
#[derive(Clone, Copy)]
struct Test {
    /// The flag.
    flag: LocalId,
    /// The block it ends.
    block: BlockId,
    /// Where it leads when the flag is `true`, and when it is `false`.
    arms: [(bool, BlockId); 2],
}

/// The branch on a local that ends `block`. Where both answers lead to one block, that
/// block tells nothing of the answer.
fn test_of(block: &BasicBlock) -> Option<Test> {
    let Some(Terminator::Switch {
        cond,
        then_block,
        else_block,
    }) = &block.terminator
    else {
        return None;
    };
    if then_block == else_block {
        return None;
    }
    Some(Test {
        flag: cond.local()?,
        block: block.id,
        arms: [(true, *then_block), (false, *else_block)],
    })
}

/// The one place in `ending` that names `target`, if it is a jump or a branch.
pub(super) fn way_to(ending: &mut Terminator, target: BlockId) -> Option<&mut BlockId> {
    let ways = match ending {
        Terminator::Goto(only) => vec![only],
        Terminator::Switch {
            then_block,
            else_block,
            ..
        } => vec![then_block, else_block],
        Terminator::Match { .. }
        | Terminator::Call { .. }
        | Terminator::Await { .. }
        | Terminator::Return(_)
        | Terminator::Throw(_) => Vec::new(),
    };
    let mut named = ways.into_iter().filter(|way| **way == target);
    named.next().filter(|_| named.next().is_none())
}

/// The ways of `body` into a test that know its answer, where all of them do.
fn known_jumps(types: &TypeInterner, body: MirBody<'_>) -> Vec<Jump> {
    let mut tests: HashMap<LocalId, Vec<Test>> = HashMap::new();
    for test in body.blocks.iter().filter_map(test_of) {
        tests.entry(test.flag).or_default().push(test);
    }
    tests.retain(|_, of_flag| of_flag.len() > 1);
    if tests.is_empty() {
        return Vec::new();
    }
    let captures = body.captures.iter().filter_map(|it| it.target_local);
    let captured: Vec<LocalId> = captures.collect();
    let private = private_locals(body.blocks, body.locals.len(), &captured);
    let assigned = body.view().assignment_counts();
    tests.retain(|flag, _| {
        let is_flag = body.local_decl(*flag).is_some_and(|decl| {
            decl.init == LocalInit::Definite && types.get(decl.ty) == Some(&Type::Bool)
        });
        // A parameter is given its value by the call.
        let times = assigned.get(flag).copied().unwrap_or_default();
        is_flag && private.contains(*flag) && times == usize::from(!body.params.contains(flag))
    });
    let graph = FlowGraph::with_yields(body.blocks, body.entry.index());
    let ways = Ways {
        body,
        dominators: graph.dominators(),
        before: graph.predecessors(),
    };
    tests
        .values()
        .flat_map(|of_flag| ways.known(of_flag))
        .collect()
}

/// How the blocks of a body are reached.
struct Ways<'a> {
    /// The body.
    body: MirBody<'a>,
    /// Which blocks every way to another passes.
    dominators: Dominators,
    /// The blocks that lead to each.
    before: Vec<Vec<usize>>,
}

impl Ways<'_> {
    /// The ways into those of `tests`, all of one flag, that are not needed.
    fn known(&self, tests: &[Test]) -> Vec<Jump> {
        let needless = tests.iter().filter_map(|test| {
            let block = self.body.blocks.get(test.block.index())?;
            let ways = self.before.get(test.block.index())?;
            if !block.statements.is_empty() || ways.is_empty() || test.block == self.body.entry {
                return None;
            }
            let mut left = test.arms.to_vec();
            let mut jumps = Vec::new();
            for from in ways {
                let mut leaving = self.body.blocks.get(*from)?.terminator.clone()?;
                way_to(&mut leaving, test.block)?;
                let answer = self.answer(tests, *from, test.block)?;
                let arm = left.iter().position(|(value, _)| *value == answer)?;
                jumps.push(Jump {
                    from: *from,
                    over: test.block,
                    to: left.swap_remove(arm).1,
                });
            }
            Some(jumps)
        });
        needless.flatten().collect()
    }

    /// The answer that a run which goes from the block at `from` to `to` had from one
    /// of `tests`.
    fn answer(&self, tests: &[Test], from: usize, to: BlockId) -> Option<bool> {
        let mut arms = tests
            .iter()
            .flat_map(|test| test.arms.map(|arm| (test.block, arm)));
        let known = arms.find(|(block, (_, arm))| {
            let is_only_way = self.before.get(arm.index()).is_some_and(|it| it.len() == 1);
            (block.index() == from && *arm == to)
                || (is_only_way && *arm != to && self.dominators.dominates(arm.index(), from))
        });
        known.map(|(_, (value, _))| value)
    }
}

#[cfg(test)]
mod tests;
