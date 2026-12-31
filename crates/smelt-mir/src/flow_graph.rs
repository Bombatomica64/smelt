//! One body's control-flow graph, and what its shape says.
//!
//! The one place that computes predecessors, a reverse post-order, loop heads,
//! cycles, dominators and post-dominators. The optimization passes and the
//! emitter differ in which edges they follow (a `yield`'s, or only a
//! terminator's), so a [`FlowGraph`] is built from edges and answers for those.
//!
//! Blocks are their positions in the body, which [`BlockId::index`] gives.

#![expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "every table has one entry per block, `FlowGraph::new` drops the edges to anything \
              else, and the counters stay below twice the number of blocks"
)]

use crate::{BasicBlock, BlockId, Terminator};

pub mod liveness;
mod local_set;
#[cfg(test)]
mod tests;

pub use local_set::LocalSet;

/// Where control can go from each block of a body.
#[derive(Debug, Clone)]
pub struct FlowGraph {
    /// The block a run starts at.
    entry: usize,
    /// The blocks each block can continue to, in the order it names them.
    successors: Vec<Vec<usize>>,
}

impl FlowGraph {
    /// The graph with an edge from each block to each of its `successors`. An
    /// edge to a block that does not exist is dropped.
    #[must_use]
    pub fn new(entry: usize, mut successors: Vec<Vec<usize>>) -> Self {
        let count = successors.len();
        for targets in &mut successors {
            targets.retain(|target| *target < count);
        }
        Self { entry, successors }
    }

    /// The graph of the edges the terminators of `blocks` name.
    #[must_use]
    pub fn of_terminators(blocks: &[BasicBlock], entry: usize) -> Self {
        Self::of(blocks, entry, |block| {
            block
                .terminator
                .as_ref()
                .map_or_default(Terminator::successors)
        })
    }

    /// The graph of every edge of `blocks`, those of a `yield` included; see
    /// [`successors_with_yields`].
    #[must_use]
    pub fn with_yields(blocks: &[BasicBlock], entry: usize) -> Self {
        Self::of(blocks, entry, successors_with_yields)
    }

    /// The graph of the edges `successors` gives each of `blocks`.
    fn of(
        blocks: &[BasicBlock],
        entry: usize,
        successors: impl Fn(&BasicBlock) -> Vec<BlockId>,
    ) -> Self {
        let positions = |block| successors(block).into_iter().map(BlockId::index).collect();
        Self::new(entry, blocks.iter().map(positions).collect())
    }

    /// The blocks each block is entered from, in ascending order, each once.
    #[must_use]
    pub fn predecessors(&self) -> Vec<Vec<usize>> {
        let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); self.successors.len()];
        for (block, targets) in self.successors.iter().enumerate() {
            for target in targets {
                if predecessors[*target].last() != Some(&block) {
                    predecessors[*target].push(block);
                }
            }
        }
        predecessors
    }

    /// The blocks `starts` lead to, themselves included, in depth-first
    /// post-order: each after the blocks it leads to, but along a cycle.
    #[must_use]
    pub fn post_order(&self, starts: impl IntoIterator<Item = usize>) -> Vec<usize> {
        let mut order = Vec::new();
        let mut seen = vec![false; self.successors.len()];
        for start in starts {
            if seen.get(start).copied().unwrap_or(true) {
                continue;
            }
            seen[start] = true;
            let mut path = vec![(start, 0)];
            while let Some((block, next)) = path.last_mut() {
                if let Some(&target) = self.successors[*block].get(*next) {
                    *next += 1;
                    if !seen[target] {
                        seen[target] = true;
                        path.push((target, 0));
                    }
                } else {
                    order.push(*block);
                    path.pop();
                }
            }
        }
        order
    }

    /// The blocks that run between `from` and `to`, two blocks of which the first
    /// comes before the second on every path: those on a path from one to the other
    /// that does not come back to `from`. `to` is one of them where such a path
    /// passes it on the way.
    #[must_use]
    pub fn between(&self, from: usize, to: usize) -> Vec<usize> {
        let mut onwards = self.clone();
        for targets in &mut onwards.successors {
            targets.retain(|target| *target != from);
        }
        let mut leads_to = vec![false; self.successors.len()];
        let back = Self::new(to, onwards.predecessors());
        for block in back.post_order(back.successors[to].iter().copied()) {
            leads_to[block] = true;
        }
        let mut between = onwards.post_order(onwards.successors[from].iter().copied());
        between.retain(|block| leads_to[*block]);
        between
    }

    /// The blocks the entry leads to, each before the blocks it leads to, but
    /// along a cycle.
    #[must_use]
    pub fn reverse_post_order(&self) -> Vec<usize> {
        let mut order = self.post_order([self.entry]);
        order.reverse();
        order
    }

    /// Whether each block heads a loop: an edge enters it from a block that
    /// does not come before it in `order`, a [`Self::reverse_post_order`].
    /// Every cycle the entry leads to has such a block.
    #[must_use]
    pub fn loop_heads(&self, order: &[usize]) -> Vec<bool> {
        let mut heads = vec![false; self.successors.len()];
        let mut passed = vec![false; self.successors.len()];
        for &block in order {
            passed[block] = true;
            for &target in &self.successors[block] {
                heads[target] |= passed[target];
            }
        }
        heads
    }

    /// Whether each block lies on a cycle: its strongly connected component has
    /// another block, or it leads to itself (Kosaraju's algorithm).
    #[must_use]
    pub fn on_cycle(&self) -> Vec<bool> {
        let count = self.successors.len();
        let predecessors = self.predecessors();
        let mut cyclic = vec![false; count];
        let mut seen = vec![false; count];
        for root in self.post_order(0..count).into_iter().rev() {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            let mut component = vec![root];
            let mut next = 0;
            while let Some(&block) = component.get(next) {
                next += 1;
                for &source in &predecessors[block] {
                    if !seen[source] {
                        seen[source] = true;
                        component.push(source);
                    }
                }
            }
            if component.len() > 1 || self.successors[root].contains(&root) {
                for block in component {
                    cyclic[block] = true;
                }
            }
        }
        cyclic
    }

    /// What every path from the entry to each block passes.
    #[must_use]
    pub fn dominators(&self) -> Dominators {
        Dominators::new(self.immediate_dominators(), self.entry)
    }

    /// What every path from each block to `exit` passes: the dominators of the
    /// graph with its edges turned round. A block with no path to `exit` is one
    /// nothing reaches.
    #[must_use]
    pub fn post_dominators(&self, exit: usize) -> Dominators {
        let turned = Self {
            entry: exit,
            successors: self.predecessors(),
        };
        turned.dominators()
    }

    /// The closest other block every path from the entry to each block passes
    /// (Cooper, Harvey and Kennedy's fixpoint over the reverse post-order).
    /// `None` for the entry and for a block it does not lead to.
    fn immediate_dominators(&self) -> Vec<Option<usize>> {
        let order = self.reverse_post_order();
        let mut place = vec![None; self.successors.len()];
        for (at, block) in order.iter().enumerate() {
            place[*block] = Some(at);
        }
        let predecessors = self.predecessors();
        // From here to the end a block is its place in `order`, so a dominator
        // is a smaller number.
        let incoming: Vec<Vec<usize>> = order
            .iter()
            .map(|block| {
                let sources = predecessors[*block].iter();
                sources.filter_map(|source| place[*source]).collect()
            })
            .collect();
        let mut above: Vec<Option<usize>> = vec![None; order.len()];
        if let Some(entry) = above.first_mut() {
            *entry = Some(0);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for at in 1..order.len() {
                let known = incoming[at]
                    .iter()
                    .copied()
                    .filter(|source| above[*source].is_some());
                let found = known.reduce(|one, other| {
                    let (mut left, mut right) = (one, other);
                    while left != right {
                        let later = if left > right { &mut left } else { &mut right };
                        *later = above[*later].unwrap_or(0);
                    }
                    left
                });
                changed |= above[at] != found;
                above[at] = found;
            }
        }
        let mut immediate = vec![None; self.successors.len()];
        for (at, block) in order.iter().enumerate().skip(1) {
            immediate[*block] = above[at].map(|dominator| order[dominator]);
        }
        immediate
    }
}

/// The blocks control can enter from `block`: a `yield`'s handler and `finally`
/// ([`crate::definite_assignment::yield_edges`]), then the terminator's.
pub(crate) fn successors_with_yields(block: &BasicBlock) -> Vec<BlockId> {
    // After every optimization pass this runs on every block, and few hold a
    // `yield`: the terminator's own list is the answer for the others.
    let ends = block
        .terminator
        .as_ref()
        .map_or_default(Terminator::successors);
    let mut yields = Vec::new();
    for statement in &block.statements {
        for edge in crate::definite_assignment::yield_edges(statement) {
            yields.push(edge.target);
        }
    }
    if yields.is_empty() {
        return ends;
    }
    yields.extend(ends);
    yields
}

/// The blocks of `blocks` whose terminator can continue to `target`.
pub fn blocks_into(blocks: &[BasicBlock], target: BlockId) -> impl Iterator<Item = &BasicBlock> {
    blocks.iter().filter(move |block| {
        let end = block.terminator.as_ref();
        end.is_some_and(|terminator| terminator.successors().contains(&target))
    })
}

/// Which blocks every path to a block passes, for the blocks the entry of a
/// [`FlowGraph`] leads to. No block dominates one of the others, or is
/// dominated by it.
#[derive(Debug, Clone)]
pub struct Dominators {
    /// The closest other dominator of each block; the entry has none.
    immediate: Vec<Option<usize>>,
    /// When a walk of the dominator tree is inside each block: it enters the
    /// block, then those it dominates, then leaves it.
    span: Vec<Option<Span>>,
}

/// The steps of a walk of the dominator tree from entering a block to leaving it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The step that enters the block.
    pub enter: usize,
    /// The step that leaves it.
    pub leave: usize,
}

impl Dominators {
    /// The relation in which `immediate` holds each block's parent in the tree
    /// with the root `entry`.
    fn new(immediate: Vec<Option<usize>>, entry: usize) -> Self {
        let count = immediate.len();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
        for (block, parent) in immediate.iter().enumerate() {
            if let Some(dominator) = parent {
                children[*dominator].push(block);
            }
        }
        let mut span = vec![None; count];
        let mut step = 0;
        let mut path: Vec<(usize, usize)> = Vec::new();
        if entry < count {
            path.push((entry, step));
        }
        while let Some(&(block, enter)) = path.last() {
            step += 1;
            if let Some(child) = children[block].pop() {
                path.push((child, step));
            } else {
                span[block] = Some(Span { enter, leave: step });
                path.pop();
            }
        }
        Self { immediate, span }
    }

    /// When the walk of the dominator tree is inside `block`; `None` when the
    /// entry does not lead to it. In order of `enter`, each block comes after
    /// those that dominate it.
    #[must_use]
    pub fn span(&self, block: usize) -> Option<Span> {
        self.span.get(block).copied().flatten()
    }

    /// Whether the entry leads to `block`.
    #[must_use]
    pub fn reached(&self, block: usize) -> bool {
        self.span(block).is_some()
    }

    /// Whether every path from the entry to `block` passes `above`. A block
    /// dominates itself.
    #[must_use]
    pub fn dominates(&self, above: usize, block: usize) -> bool {
        self.span(above)
            .zip(self.span(block))
            .is_some_and(|(outer, inner)| outer.enter <= inner.enter && inner.leave <= outer.leave)
    }

    /// The closest other block that dominates `block`.
    #[must_use]
    pub fn immediate(&self, block: usize) -> Option<usize> {
        self.immediate.get(block).copied().flatten()
    }

    /// The closest block that dominates every one of `blocks`, one of them
    /// included. `None` when there are none, or the entry does not lead to one
    /// of them.
    #[must_use]
    pub fn closest_common(&self, blocks: impl IntoIterator<Item = usize>) -> Option<usize> {
        let mut blocks = blocks.into_iter();
        let mut common = blocks.next().filter(|block| self.reached(*block))?;
        for block in blocks {
            while !self.dominates(common, block) {
                common = self.immediate(common)?;
            }
        }
        Some(common)
    }
}
