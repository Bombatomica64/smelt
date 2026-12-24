//! Liveness against its definition, on random bodies.

use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use smelt_hir::{FileId, Span};

use super::{Liveness, Point};
use crate::definite_assignment::yield_edges;
use crate::{
    BasicBlock, BlockId, Edge, ExceptionHandler, GeneratorCleanup, LocalId, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// How many locals the bodies have: past one word of a bit set.
const LOCALS: u32 = 67;

/// The locals the bodies use, on both sides of the word's end.
fn local() -> impl Strategy<Value = LocalId> {
    prop::sample::select(vec![0, 1, 63, 64, 66]).prop_map(LocalId)
}

/// A read of one local.
fn read() -> impl Strategy<Value = Operand> {
    local().prop_map(|from| Operand::Copy(Place::Local(from)))
}

/// One of `count` blocks.
fn block_of(count: u32) -> impl Strategy<Value = BlockId> {
    (0..count).prop_map(BlockId)
}

/// A handler in one of `count` blocks, or none.
fn handler(count: u32) -> impl Strategy<Value = Option<ExceptionHandler>> {
    prop::option::of((block_of(count), prop::option::of(local())).prop_map(
        |(catch_block, exception_local)| ExceptionHandler {
            catch_block,
            exception_local,
        },
    ))
}

/// A copy, or a `yield` that can leave for some of `count` blocks.
fn statement(count: u32) -> impl Strategy<Value = Statement> {
    let finally = prop::option::of(
        (block_of(count), block_of(count))
            .prop_map(|(block, after)| GeneratorCleanup { block, after }),
    );
    let yielded = (read(), handler(count), finally).prop_map(|(value, unwind, cleanup)| {
        Rvalue::GeneratorYield {
            value,
            unwind,
            cleanup,
            delegate: None,
        }
    });
    let value = prop_oneof![3 => read().prop_map(Rvalue::Use), 1 => yielded];
    (local(), value).prop_map(|(dest, value)| Statement::Assign { dest, value })
}

/// An end of a block that leads to some of `count` blocks.
fn terminator(count: u32) -> impl Strategy<Value = Terminator> {
    prop_oneof![
        block_of(count).prop_map(Terminator::Goto),
        (read(), block_of(count), block_of(count)).prop_map(|(cond, then_block, else_block)| {
            Terminator::Switch {
                cond,
                then_block,
                else_block,
            }
        }),
        (read(), local(), block_of(count), handler(count)).prop_map(
            |(future, dest, target, unwind)| Terminator::Await {
                future,
                dest,
                target,
                unwind,
            }
        ),
        read().prop_map(Terminator::Throw),
    ]
}

/// A body of a few blocks, loops and unreachable blocks among them.
fn body() -> impl Strategy<Value = Vec<BasicBlock>> {
    (1_u32..6).prop_flat_map(|count| {
        let contents = (
            prop::collection::vec(statement(count), 0..4),
            terminator(count),
        );
        let size = usize::try_from(count).unwrap_or(usize::MAX);
        prop::collection::vec(contents, size).prop_map(|filled| {
            (0..)
                .map(BlockId)
                .zip(filled)
                .map(|(id, (statements, end))| BasicBlock {
                    id,
                    statements,
                    terminator: Some(end),
                    method_walk: false,
                    span: Span::new(FileId(0), 0, 0),
                })
                .collect()
        })
    })
}

/// Whether some path from before the point `index` of `start` reads `local`
/// before writing it, by walking every path. The point after the last statement
/// is the terminator.
fn read_from(
    blocks: &[BasicBlock],
    (start, index): (usize, usize),
    local: LocalId,
    leaves: fn(&Statement) -> Vec<Edge>,
) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut pending = vec![(start, index)];
    while let Some((block, at)) = pending.pop() {
        if !seen.insert((block, at)) {
            continue;
        }
        let mut reads = false;
        let mut note = |other| reads |= other == local;
        let edges = if let Some(statement) = blocks[block].statements.get(at) {
            statement.read_locals(&mut note);
            if statement.defs() != Some(local) {
                pending.push((block, at + 1));
            }
            leaves(statement)
        } else {
            let end = blocks[block].terminator.as_ref();
            end.map_or_default(|terminator| {
                terminator.read_locals(&mut note);
                terminator.edges()
            })
        };
        if reads {
            return true;
        }
        let kept = edges.into_iter().filter(|edge| edge.defines != Some(local));
        pending.extend(kept.map(|edge| (edge.target.index(), 0)));
    }
    false
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 400,
        rng_seed: RngSeed::Fixed(0x11fe),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// What is live on entry to a block, with and without the edges of a
    /// `yield`, and what is live after each statement.
    #[test]
    fn answers_match_their_definition(blocks in body()) {
        let count = usize::try_from(LOCALS).unwrap_or(usize::MAX);
        let every = Liveness::of(&blocks, count);
        let ends = Liveness::of_terminators(&blocks, count);
        for local in (0..LOCALS).map(LocalId) {
            for block in &blocks {
                let start = (block.id.index(), 0);
                prop_assert_eq!(
                    every.at_entry(block.id, local),
                    read_from(&blocks, start, local, yield_edges)
                );
                prop_assert_eq!(
                    ends.at_entry(block.id, local),
                    read_from(&blocks, start, local, |_| Vec::new())
                );
            }
        }
        for mut block in blocks.clone() {
            let position = block.id.index();
            let mut found = Vec::new();
            every.walk_back(&mut block, |point, live| {
                if let Point::Statement(index, statement) = point {
                    found.push((index, yield_edges(statement), live.clone()));
                }
            });
            for (index, edges, live) in found {
                for local in (0..LOCALS).map(LocalId) {
                    // On some way out of it: on to the next point, or away.
                    let expected = read_from(&blocks, (position, index + 1), local, yield_edges)
                        || edges.iter().any(|edge| {
                            edge.defines != Some(local)
                                && read_from(&blocks, (edge.target.index(), 0), local, yield_edges)
                        });
                    prop_assert_eq!(live.contains(local), expected);
                }
            }
        }
    }
}
