//! Each answer against its definition, on random graphs and on the shapes
//! where an algorithm for it goes wrong.

use proptest::prelude::*;
use proptest::test_runner::RngSeed;

use super::FlowGraph;

/// The blocks `start` leads to without entering `avoided`, by the definition.
fn reach(edges: &[Vec<usize>], start: usize, avoided: Option<usize>) -> Vec<bool> {
    let mut seen = vec![false; edges.len()];
    let mut pending = vec![start];
    while let Some(block) = pending.pop() {
        if Some(block) != avoided && !std::mem::replace(&mut seen[block], true) {
            pending.extend(&edges[block]);
        }
    }
    seen
}

/// Checks every answer about the graph of `edges` from block 0.
fn check(edges: &[Vec<usize>]) {
    let blocks = 0..edges.len();
    let graph = FlowGraph::new(0, edges.to_vec());
    let reached = reach(edges, 0, None);

    for (block, sources) in graph.predecessors().iter().enumerate() {
        let named: Vec<usize> = blocks
            .clone()
            .filter(|source| edges[*source].contains(&block))
            .collect();
        assert_eq!(*sources, named, "predecessors of {block}");
    }

    let order = graph.reverse_post_order();
    let mut visited = order.clone();
    visited.sort_unstable();
    let live: Vec<usize> = blocks.clone().filter(|block| reached[*block]).collect();
    assert_eq!(visited, live, "the order has each reached block once");

    // Without the edges into loop heads that go back, no cycle is left.
    let heads = graph.loop_heads(&order);
    let place = |block: usize| order.iter().position(|other| *other == block);
    for &block in &order {
        for &target in &edges[block] {
            assert!(place(block) < place(target) || heads[target]);
        }
    }

    let cyclic: Vec<bool> = blocks
        .clone()
        .map(|block| {
            let next = edges[block].iter();
            next.into_iter()
                .any(|target| reach(edges, *target, None)[block])
        })
        .collect();
    assert_eq!(graph.on_cycle(), cyclic);

    let dominators = graph.dominators();
    let dominates = |above: usize, block: usize| {
        reached[above] && reached[block] && !reach(edges, 0, Some(above))[block]
    };
    for block in blocks.clone() {
        assert_eq!(dominators.reached(block), reached[block]);
        let above: Vec<usize> = blocks
            .clone()
            .filter(|above| dominates(*above, block))
            .collect();
        for other in blocks.clone() {
            assert_eq!(dominators.dominates(other, block), above.contains(&other));
            let shared = above.iter().copied().filter(|it| dominates(*it, other));
            let closest = shared.max_by_key(|it| dominators.span(*it).map(|span| span.enter));
            assert_eq!(dominators.closest_common([block, other]), closest);
        }
        // The immediate one is dominated by all the other strict ones.
        let strict = || above.iter().copied().filter(|it| *it != block);
        let immediate = strict().find(|it| strict().all(|other| dominates(other, *it)));
        assert_eq!(dominators.immediate(block), immediate);
    }

    // Post-dominance: every path to the exit, the last block, passes it.
    let exit = edges.len() - 1;
    let after = graph.post_dominators(exit);
    for block in blocks.clone() {
        let leaves = reach(edges, block, None)[exit];
        assert_eq!(after.reached(block), leaves);
        for below in blocks.clone() {
            let passes = leaves && !reach(edges, block, Some(below))[exit];
            assert_eq!(after.dominates(below, block), passes);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 400,
        rng_seed: RngSeed::Fixed(0x5e17),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Small graphs, dense and sparse, with unreachable blocks, self-loops,
    /// repeated edges and loops of two entries.
    #[test]
    fn answers_match_their_definitions(
        edges in (1_usize..9).prop_flat_map(|count| {
            prop::collection::vec(prop::collection::vec(0..count, 0..4), count)
        })
    ) {
        check(&edges);
    }
}

/// The two arms of a branch inside a loop meet again before the loop's test.
#[test]
fn a_branch_in_a_loop_rejoins() {
    // 0 -> 1; 1 -> 2 | 6; 2 -> 3 | 4; 3, 4 -> 5; 5 -> 1.
    let edges = vec![
        vec![1],
        vec![2, 6],
        vec![3, 4],
        vec![5],
        vec![5],
        vec![1],
        vec![],
    ];
    check(&edges);
    let graph = FlowGraph::new(0, edges);
    assert_eq!(graph.post_dominators(6).immediate(2), Some(5));
    assert_eq!(graph.dominators().immediate(5), Some(2));
    assert_eq!(
        graph.loop_heads(&graph.reverse_post_order()),
        [false, true, false, false, false, false, false]
    );
}

/// The walk takes the first successor first, which the passes'
/// iteration order, and so their widening, depends on.
#[test]
fn the_first_successor_is_visited_first() {
    let graph = FlowGraph::new(0, vec![vec![1, 2], vec![3], vec![3], vec![]]);
    assert_eq!(graph.reverse_post_order(), [0, 2, 1, 3]);
}

/// An edge or an entry that names no block is no edge and no entry.
#[test]
fn a_block_that_does_not_exist_is_ignored() {
    let graph = FlowGraph::new(0, vec![vec![7, 1], vec![]]);
    assert_eq!(graph.reverse_post_order(), [0, 1]);
    let nowhere = FlowGraph::new(5, vec![vec![1], vec![]]);
    assert!(nowhere.reverse_post_order().is_empty());
    assert!(!nowhere.dominators().reached(0));
}

/// A body long enough to overflow the stack of a recursive walk.
#[test]
fn a_long_body_does_not_recurse() {
    let count = 200_000;
    let graph = FlowGraph::new(0, (1..=count).map(|next| vec![next]).collect());
    assert_eq!(graph.reverse_post_order().len(), count);
    assert!(graph.dominators().dominates(0, count - 1));
    assert!(!graph.on_cycle().contains(&true));
}
