//! How many loops each block is in.

use std::collections::{HashMap, HashSet};

use crate::BasicBlock;

/// Per block, the number of loop heads whose loop contains it.
///
/// An edge to a block that comes no later in `order` (reverse post-order)
/// closes a loop. The loop is every block that reaches the edge without passing
/// the head. The number only weighs one place in a body against another, so a
/// graph with a second way into a loop needs no special care.
pub(super) fn depths(
    blocks: &[BasicBlock],
    predecessors: &[Vec<usize>],
    order: &[usize],
) -> Vec<u32> {
    let position: HashMap<usize, usize> = order
        .iter()
        .enumerate()
        .map(|(position, block)| (*block, position))
        .collect();
    let mut depths = vec![0_u32; blocks.len()];
    for (head, sources) in predecessors.iter().enumerate() {
        let Some(at) = position.get(&head) else {
            continue;
        };
        let mut pending: Vec<usize> = sources
            .iter()
            .copied()
            .filter(|source| position.get(source).is_some_and(|from| from >= at))
            .collect();
        if pending.is_empty() {
            continue;
        }
        let mut members = HashSet::from([head]);
        while let Some(block) = pending.pop() {
            if members.insert(block) {
                pending.extend(predecessors.get(block).into_iter().flatten());
            }
        }
        for member in members {
            if let Some(depth) = depths.get_mut(member) {
                *depth = depth.saturating_add(1);
            }
        }
    }
    depths
}
