//! A `catch` block written once.
//!
//! Every throwing call and `await` of a `try` body has an unwind edge to the
//! same `catch` block. Emitting the block at each of them pastes its body once
//! per failing arm (twice for a fallible call, whose panic arm is a second
//! one). A person porting the source writes it once, which in Rust is a
//! labelled block the failing arms leave with the caught value:
//!
//! ```text
//! let error: E;
//! 'smelt_catch_H: {
//!     'smelt_try_H: {
//!         let a = match first() { Ok(v) => v, Err(e) => { error = e; break 'smelt_try_H; } };
//!         let b = match second(a) { Ok(v) => v, Err(e) => { error = e; break 'smelt_try_H; } };
//!         ..
//!         break 'smelt_catch_H;
//!     }
//!     <the catch block>
//! }
//! <the code after the try>
//! ```
//!
//! `H` is the `catch` block's MIR id. The outer label is written only when the
//! `try` body can run to its end. The success path gains no closure, no
//! allocation and no clone: both labels are plain jumps.
//!
//! **Criterion.** A `catch` block is labelled when two or more edges enter it
//! (throwing calls, `await`s, `throw` statements of the `try` body). With one
//! edge there is nothing to write twice, and the plain `match` of
//! `control_flow::calls` reads better: its two failure channels are settled
//! into one `Err` arm, which holds the block.
//!
//! **Where it opens.** The labelled block must enclose every edge into `H`,
//! so it opens at the immediate dominator `B` of `H`: before `B`'s terminator
//! (its statements run before any edge into `H`), or before `B` itself when
//! `B` heads a loop the `catch` block lies outside of. While it is open an edge
//! to `H` is a jump (`ControlFlowState::open_catches`), wherever in the body,
//! nested loops included, it is found.
//!
//! **Where it ends.** At the code after the `try` ([`FunctionEmitter::catch_region_end`]),
//! emitted once after the block in the region around it.
//!
//! When a block cannot be opened (a binding would have to be declared ahead of
//! it and has no declaration form) emission falls back to the per-arm form,
//! which is always correct.

use super::control_flow::{Continuation, control_flow_successors};
use super::flow_state::Flow;
use super::*;

/// The edges entering one `catch` block, and where its labelled block opens.
#[derive(Clone, Copy, Debug)]
pub(super) struct CatchEntry {
    /// The `catch` block.
    handler: smelt_mir::BlockId,
    /// The immediate dominator of `handler`.
    root: smelt_mir::BlockId,
    /// The binding every unwind edge stores the caught value into.
    exception_local: Option<LocalId>,
    /// How many edges enter `handler`.
    edges: usize,
}

/// Which part of the root block the labelled block encloses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RegionStart {
    /// The whole block: it heads a loop the `catch` block is outside of.
    Block,
    /// The block's terminator; its statements are already written.
    Terminator,
}

/// The `catch` blocks of `function` that unwind edges enter, with the block
/// each one's labelled block opens at.
///
/// A `catch` block whose edges disagree on the binding is left out, and so is
/// the function's entry (which nothing dominates).
pub(super) fn catch_entries(function: &MirFunction) -> Vec<CatchEntry> {
    // A function with no `try` has no unwind edge: nothing to find, and no
    // dominator tree to build for it.
    let unwinds = |block: &BasicBlock| {
        matches!(
            &block.terminator,
            Some(
                Terminator::Call {
                    unwind: Some(_),
                    ..
                } | Terminator::Await {
                    unwind: Some(_),
                    ..
                }
            )
        )
    };
    if !function.blocks.iter().any(unwinds) {
        return Vec::new();
    }
    let successors: Vec<Vec<usize>> = function
        .blocks
        .iter()
        .map(|block| {
            block
                .terminator
                .as_ref()
                .map_or_default(control_flow_successors)
                .into_iter()
                .filter_map(|next| usize::try_from(next.0).ok())
                .collect()
        })
        .collect();
    let Ok(entry) = usize::try_from(function.entry.0) else {
        return Vec::new();
    };
    let dominators = immediate_dominators(&successors, entry);
    let mut entries: Vec<CatchEntry> = Vec::new();
    // Each handler's position in `entries`, so a block's lookup does not scan
    // every `try` of the function.
    let mut by_handler: HashMap<smelt_mir::BlockId, usize> = HashMap::new();
    let mut rejected = BlockIdSet::default();
    let live = |block: &BasicBlock| {
        usize::try_from(block.id.0)
            .is_ok_and(|index| index == entry || dominators.get(index).is_some_and(Option::is_some))
    };
    for block in function.blocks.iter().filter(|block| live(block)) {
        let Some(Terminator::Call { unwind, .. } | Terminator::Await { unwind, .. }) =
            &block.terminator
        else {
            continue;
        };
        let Some(handler) = unwind else { continue };
        if let Some(known) = by_handler
            .get(&handler.catch_block)
            .and_then(|index| entries.get(*index))
        {
            if known.exception_local != handler.exception_local {
                rejected.insert(handler.catch_block);
            }
            continue;
        }
        let dominator = usize::try_from(handler.catch_block.0)
            .ok()
            .and_then(|index| dominators.get(index).copied().flatten())
            .and_then(|index| u32::try_from(index).ok());
        if let Some(root) = dominator {
            by_handler.insert(handler.catch_block, entries.len());
            entries.push(CatchEntry {
                handler: handler.catch_block,
                root: smelt_mir::BlockId(root),
                exception_local: handler.exception_local,
                edges: 0,
            });
        }
    }
    let mut edges: HashMap<smelt_mir::BlockId, usize> = HashMap::new();
    for block in function.blocks.iter().filter(|block| live(block)) {
        let Some(terminator) = &block.terminator else {
            continue;
        };
        for next in control_flow_successors(terminator) {
            if by_handler.contains_key(&next) {
                let count = edges.entry(next).or_default();
                *count = count.saturating_add(1);
            }
        }
    }
    entries.retain(|known| !rejected.contains(&known.handler));
    for known in &mut entries {
        known.edges = edges.get(&known.handler).copied().unwrap_or_default();
    }
    entries
}

/// The blocks on some cycle of the graph `successors` describes: those in a
/// strongly connected component of two or more blocks, or with an edge to
/// themselves (Tarjan's algorithm, iterative).
fn blocks_on_cycles(successors: &[Vec<usize>]) -> Vec<usize> {
    /// Tarjan's bookkeeping for one block.
    #[derive(Clone, Copy)]
    struct Visit {
        /// Discovery order; `None` until visited.
        index: Option<usize>,
        /// The lowest discovery order reachable through the walk's tree.
        low: usize,
        /// Whether the block is on the component stack.
        on_stack: bool,
    }
    let count = successors.len();
    let mut visits = vec![
        Visit {
            index: None,
            low: 0,
            on_stack: false,
        };
        count
    ];
    let mut stack: Vec<usize> = Vec::new();
    let mut next_index = 0_usize;
    let mut cyclic = Vec::new();
    for start in 0..count {
        if visits.get(start).is_some_and(|visit| visit.index.is_some()) {
            continue;
        }
        let mut work: Vec<(usize, usize)> = vec![(start, 0)];
        while let Some(&(block, edge)) = work.last() {
            if edge == 0
                && let Some(visit) = visits.get_mut(block)
            {
                *visit = Visit {
                    index: Some(next_index),
                    low: next_index,
                    on_stack: true,
                };
                next_index = next_index.saturating_add(1);
                stack.push(block);
            }
            if let Some(&next) = successors.get(block).and_then(|list| list.get(edge)) {
                if let Some(top) = work.last_mut() {
                    top.1 = edge.saturating_add(1);
                }
                let Some(&target) = visits.get(next) else {
                    continue;
                };
                match target.index {
                    None => work.push((next, 0)),
                    Some(index) if target.on_stack => {
                        if let Some(visit) = visits.get_mut(block) {
                            visit.low = visit.low.min(index);
                        }
                    }
                    Some(_) => {}
                }
                continue;
            }
            work.pop();
            let Some(&finished) = visits.get(block) else {
                continue;
            };
            if let Some(&(parent, _)) = work.last()
                && let Some(visit) = visits.get_mut(parent)
            {
                visit.low = visit.low.min(finished.low);
            }
            if finished.index == Some(finished.low) {
                let mut component = Vec::new();
                while let Some(member) = stack.pop() {
                    if let Some(visit) = visits.get_mut(member) {
                        visit.on_stack = false;
                    }
                    component.push(member);
                    if member == block {
                        break;
                    }
                }
                let loops_to_itself = successors
                    .get(block)
                    .is_some_and(|list| list.contains(&block));
                if component.len() > 1 || loops_to_itself {
                    cyclic.extend(component);
                }
            }
        }
    }
    cyclic
}

/// Each block's position in a depth-first walk of the dominator tree, so
/// whether one block dominates another is two comparisons.
#[derive(Debug)]
pub(super) struct DominatorTree {
    /// When the walk enters each block; `usize::MAX` for one the entry does
    /// not reach.
    enter: Vec<usize>,
    /// When the walk leaves each block.
    leave: Vec<usize>,
    /// For each block, when the walk enters each of its predecessors, in
    /// ascending order; `usize::MAX` for one the entry does not reach.
    predecessor_entries: Vec<Vec<usize>>,
}

impl DominatorTree {
    /// The dominator tree of the graph `successors` from `entry`.
    fn of(successors: &[Vec<usize>], entry: usize) -> Self {
        let count = successors.len();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
        if entry < count {
            for (block, parent) in immediate_dominators(successors, entry)
                .into_iter()
                .enumerate()
            {
                if let Some(list) = parent.and_then(|dominator| children.get_mut(dominator)) {
                    list.push(block);
                }
            }
        }
        let mut enter = vec![usize::MAX; count];
        let mut leave = vec![usize::MAX; count];
        let mut clock = 0_usize;
        let mut stack = if entry < count {
            vec![(entry, false)]
        } else {
            Vec::new()
        };
        while let Some((block, left)) = stack.pop() {
            let stamp = if left {
                leave.get_mut(block)
            } else {
                enter.get_mut(block)
            };
            if let Some(slot) = stamp {
                *slot = clock;
            }
            clock = clock.saturating_add(1);
            if !left {
                stack.push((block, true));
                stack.extend(
                    children
                        .get(block)
                        .into_iter()
                        .flatten()
                        .map(|child| (*child, false)),
                );
            }
        }
        let mut predecessor_entries: Vec<Vec<usize>> = vec![Vec::new(); count];
        for (block, list) in successors.iter().enumerate() {
            let time = enter.get(block).copied().unwrap_or(usize::MAX);
            for successor in list {
                if let Some(entries) = predecessor_entries.get_mut(*successor) {
                    entries.push(time);
                }
            }
        }
        for entries in &mut predecessor_entries {
            entries.sort_unstable();
        }
        Self {
            enter,
            leave,
            predecessor_entries,
        }
    }

    /// Whether an edge enters `block` from a block the entry does not reach
    /// or one `dominator` dominates. Predecessors sorted by entry time make
    /// that a search, not a scan: a block's dominated blocks are the ones
    /// entered while it is open.
    fn entered_from_outside(&self, block: usize, dominator: usize) -> bool {
        let Some(entries) = self.predecessor_entries.get(block) else {
            return false;
        };
        if entries.last() == Some(&usize::MAX) {
            return true;
        }
        let (Some(&start), Some(&finish)) = (self.enter.get(dominator), self.leave.get(dominator))
        else {
            return false;
        };
        if start == usize::MAX {
            return false;
        }
        let first = entries.partition_point(|time| *time < start);
        entries.get(first).is_some_and(|time| *time < finish)
    }

    /// Whether the entry reaches `block`.
    fn reachable(&self, block: usize) -> bool {
        self.enter
            .get(block)
            .is_some_and(|time| *time != usize::MAX)
    }

    /// Whether every path from the entry to `block` passes `dominator`
    /// (a block dominates itself). False for a block the entry does not reach.
    fn dominates(&self, dominator: usize, block: usize) -> bool {
        self.reachable(dominator)
            && self.reachable(block)
            && self.enter.get(dominator) <= self.enter.get(block)
            && self.leave.get(block) <= self.leave.get(dominator)
    }
}

/// The immediate dominator of every block reachable from `entry`, by the
/// Cooper, Harvey and Kennedy iteration over reverse postorder. `None` for the
/// entry and for an unreachable block.
fn immediate_dominators(successors: &[Vec<usize>], entry: usize) -> Vec<Option<usize>> {
    let count = successors.len();
    let mut postorder_of = vec![usize::MAX; count];
    let mut postorder = Vec::with_capacity(count);
    let mut seen = vec![false; count];
    let mut stack = vec![(entry, 0_usize)];
    if let Some(slot) = seen.get_mut(entry) {
        *slot = true;
    }
    while let Some((block, next)) = stack.pop() {
        let Some(&successor) = successors.get(block).and_then(|list| list.get(next)) else {
            if let Some(slot) = postorder_of.get_mut(block) {
                *slot = postorder.len();
            }
            postorder.push(block);
            continue;
        };
        stack.push((block, next.saturating_add(1)));
        if let Some(slot) = seen.get_mut(successor)
            && !*slot
        {
            *slot = true;
            stack.push((successor, 0));
        }
    }
    let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); count];
    for &block in &postorder {
        for &successor in successors.get(block).map_or_default(Vec::as_slice) {
            if let Some(list) = predecessors.get_mut(successor) {
                list.push(block);
            }
        }
    }
    let mut dominators: Vec<Option<usize>> = vec![None; count];
    if let Some(slot) = dominators.get_mut(entry) {
        *slot = Some(entry);
    }
    let order = |block: usize| postorder_of.get(block).copied().unwrap_or(usize::MAX);
    let mut changed = true;
    while changed {
        changed = false;
        for &block in postorder.iter().rev().filter(|block| **block != entry) {
            let mut chosen: Option<usize> = None;
            for &predecessor in predecessors.get(block).map_or_default(Vec::as_slice) {
                if dominators.get(predecessor).copied().flatten().is_none() {
                    continue;
                }
                chosen = Some(match chosen {
                    None => predecessor,
                    Some(current) => {
                        let (mut left, mut right) = (predecessor, current);
                        while left != right {
                            while order(left) < order(right) {
                                left = dominators.get(left).copied().flatten().unwrap_or(entry);
                            }
                            while order(right) < order(left) {
                                right = dominators.get(right).copied().flatten().unwrap_or(entry);
                            }
                        }
                        left
                    }
                });
            }
            if let Some(slot) = dominators.get_mut(block)
                && *slot != chosen
            {
                *slot = chosen;
                changed = true;
            }
        }
    }
    if let Some(slot) = dominators.get_mut(entry) {
        *slot = None;
    }
    dominators
}

/// For each block of a function, the locals some path from its start reads
/// before writing them.
#[derive(Debug)]
pub(super) struct LiveLocals {
    /// One bit per local, per block.
    blocks: Vec<Vec<u64>>,
}

impl LiveLocals {
    /// Backward dataflow over `function` to the least fixpoint. A call's
    /// result is written on its normal edge and the handler's binding on its
    /// unwind edge (`Terminator::edges`).
    fn of(function: &MirFunction) -> Self {
        let words = function.locals.len().div_ceil(64);
        let mut blocks = vec![vec![0_u64; words]; function.blocks.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for (index, block) in function.blocks.iter().enumerate().rev() {
                let mut live = vec![0_u64; words];
                if let Some(terminator) = &block.terminator {
                    for edge in terminator.edges() {
                        let Some(mut incoming) = usize::try_from(edge.target.0)
                            .ok()
                            .and_then(|target| blocks.get(target))
                            .cloned()
                        else {
                            continue;
                        };
                        if let Some(local) = edge.defines {
                            Self::set(&mut incoming, local, false);
                        }
                        for (word, other) in live.iter_mut().zip(&incoming) {
                            *word |= *other;
                        }
                    }
                    terminator.read_locals(|local| Self::set(&mut live, local, true));
                }
                for statement in block.statements.iter().rev() {
                    if let Some(local) = statement.defs() {
                        Self::set(&mut live, local, false);
                    }
                    statement.read_locals(|local| Self::set(&mut live, local, true));
                }
                if let Some(slot) = blocks.get_mut(index)
                    && *slot != live
                {
                    *slot = live;
                    changed = true;
                }
            }
        }
        Self { blocks }
    }

    /// The word and mask of `local`.
    pub(super) fn bit(local: LocalId) -> Option<(usize, u64)> {
        let index = usize::try_from(local.0).ok()?;
        let shift = u32::try_from(index.checked_rem(64)?).ok()?;
        Some((index.checked_div(64)?, 1_u64.checked_shl(shift)?))
    }

    /// Add `local` to `set`, or remove it.
    fn set(set: &mut [u64], local: LocalId, present: bool) {
        if let Some((word, mask)) = Self::bit(local)
            && let Some(slot) = set.get_mut(word)
        {
            if present {
                *slot |= mask;
            } else {
                *slot &= !mask;
            }
        }
    }

    /// Whether `local` is live at the start of `block`.
    fn at(&self, block: smelt_mir::BlockId, local: LocalId) -> bool {
        Self::bit(local).is_some_and(|(word, mask)| {
            usize::try_from(block.0)
                .ok()
                .and_then(|index| self.blocks.get(index))
                .and_then(|set| set.get(word))
                .is_some_and(|bits| bits & mask != 0)
        })
    }
}

/// The blocks around a `catch` region that emission does not walk through.
struct RegionEdges {
    /// Blocks where the enclosing walk ends by writing nothing: control falls
    /// out of the text emitted so far.
    falls: Vec<smelt_mir::BlockId>,
    /// Blocks an edge to which is written as a jump.
    jumps: Vec<smelt_mir::BlockId>,
}

impl RegionEdges {
    /// Whether the walk stops at `block`.
    fn contains(&self, block: smelt_mir::BlockId) -> bool {
        self.falls.contains(&block) || self.jumps.contains(&block)
    }

    /// Every such block.
    fn all(&self) -> Vec<smelt_mir::BlockId> {
        self.falls.iter().chain(&self.jumps).copied().collect()
    }
}

impl FunctionEmitter<'_> {
    /// The function's `catch` blocks (see [`catch_entries`]).
    fn catch_entry_table(&self) -> &[CatchEntry] {
        self.caches
            .catch_entries
            .get_or_init(|| catch_entries(self.function))
    }

    /// Whether `block` is a `catch` block an unwind edge enters with the caught
    /// value bound: outside a labelled `catch` it can only be written in the
    /// arm that binds the value, never at a place a jump leads to.
    pub(super) fn takes_caught_value(&self, block: smelt_mir::BlockId) -> bool {
        self.catch_entry_table()
            .iter()
            .any(|entry| entry.handler == block && entry.exception_local.is_some())
    }

    /// The `catch` entries whose region opens at `block`, in table order.
    fn entries_rooted_at(&self, block: smelt_mir::BlockId) -> Vec<CatchEntry> {
        let table = self.catch_entry_table();
        let roots = self.caches.catch_roots.get_or_init(|| {
            let mut roots: HashMap<smelt_mir::BlockId, Vec<usize>> = HashMap::new();
            for (index, entry) in table.iter().enumerate() {
                roots.entry(entry.root).or_default().push(index);
            }
            roots
        });
        roots.get(&block).map_or_default(|indices| {
            indices
                .iter()
                .filter_map(|index| table.get(*index).copied())
                .collect()
        })
    }

    /// Each block's predecessors, computed once per function.
    fn predecessors(&self) -> &[Vec<smelt_mir::BlockId>] {
        self.caches.block_predecessors.get_or_init(|| {
            let mut predecessors: Vec<Vec<smelt_mir::BlockId>> =
                vec![Vec::new(); self.function.blocks.len()];
            for block in &self.function.blocks {
                for next in self.successors_of(block.id) {
                    if let Some(list) = usize::try_from(next.0)
                        .ok()
                        .and_then(|index| predecessors.get_mut(index))
                    {
                        list.push(block.id);
                    }
                }
            }
            predecessors
        })
    }

    /// Whether `block` lies on a cycle of the control-flow graph. A block on
    /// none cannot reach itself, whatever a walk avoids, so the walks that ask
    /// it of each region need not explore the rest of the function.
    pub(super) fn on_cycle(&self, block: smelt_mir::BlockId) -> bool {
        self.caches
            .cycle_blocks
            .get_or_init(|| {
                blocks_on_cycles(&self.successor_indices())
                    .into_iter()
                    .filter_map(|index| u32::try_from(index).ok().map(smelt_mir::BlockId))
                    .collect()
            })
            .contains(&block)
    }

    /// Each block's successors, by index.
    fn successor_indices(&self) -> Vec<Vec<usize>> {
        self.function
            .blocks
            .iter()
            .map(|block| {
                self.successors_of(block.id)
                    .into_iter()
                    .filter_map(|next| usize::try_from(next.0).ok())
                    .collect()
            })
            .collect()
    }

    /// The function's dominator tree, computed once.
    fn dominator_tree(&self) -> &DominatorTree {
        self.caches.dominator_tree.get_or_init(|| {
            DominatorTree::of(
                &self.successor_indices(),
                usize::try_from(self.function.entry.0).unwrap_or(usize::MAX),
            )
        })
    }

    /// Whether an edge enters `block` from a block it dominates, itself
    /// included: a back edge, which makes `block` the header of a natural loop.
    pub(super) fn dominates_a_predecessor(&self, block: smelt_mir::BlockId) -> bool {
        usize::try_from(block.0)
            .ok()
            .and_then(|index| self.predecessors().get(index))
            .is_some_and(|sources| sources.iter().any(|source| self.dominates(block, *source)))
    }

    /// Whether every path from the entry to `block` passes `dominator` (a block
    /// dominates itself).
    pub(super) fn dominates(
        &self,
        dominator: smelt_mir::BlockId,
        block: smelt_mir::BlockId,
    ) -> bool {
        let position = |id: smelt_mir::BlockId| usize::try_from(id.0).unwrap_or(usize::MAX);
        self.dominator_tree()
            .dominates(position(dominator), position(block))
    }

    /// The successors of `block`.
    fn successors_of(&self, block: smelt_mir::BlockId) -> Vec<smelt_mir::BlockId> {
        self.block(block)
            .ok()
            .and_then(|found| found.terminator.as_ref())
            .map_or_default(control_flow_successors)
    }

    /// Write the labelled block of a `catch` whose region opens at `block`,
    /// with the code after it, and answer whether it did. The caller then has
    /// nothing left to emit from `block` on.
    pub(super) fn emit_catch_region(
        &self,
        block: &BasicBlock,
        start: RegionStart,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        let mut rooted = self.entries_rooted_at(block.id);
        rooted.retain(|entry| !self.flow.catch_is_open(entry.handler));
        if rooted.is_empty() {
            return Ok(false);
        }
        let edges = self.region_edges(block.id, continuation);
        let boundaries = edges.all();
        let reaches = |from: smelt_mir::BlockId, to: smelt_mir::BlockId| {
            self.block_reaches_target_avoiding(from, to, &boundaries, &mut BlockIdSet::default())
        };
        // The `catch` of an enclosing `try` is reached from the one of a
        // nested `try`, never the other way round, and opens first.
        let siblings = self.entries_rooted_at(block.id);
        let mut ordered = rooted;
        if ordered.len() > 1 {
            ordered.sort_by_key(|entry| {
                siblings
                    .iter()
                    .filter(|other| {
                        other.handler != entry.handler && reaches(entry.handler, other.handler)
                    })
                    .count()
            });
        }
        let cycles: Vec<smelt_mir::BlockId> = if self.on_cycle(block.id) {
            self.successors_of(block.id)
                .into_iter()
                .filter(|&successor| reaches(successor, block.id))
                .collect()
        } else {
            Vec::new()
        };
        let heads_loop = cycles
            .iter()
            .any(|&successor| self.is_back_edge_target(successor, block.id));
        // A block inside a cycle no generated loop is open for (the walker
        // peels a loop's first iteration when it cannot open the loop at its
        // header) cannot root a labelled block: the region would enclose the
        // cycle's back edge with no loop to `continue`. The handler is then
        // written in each arm, as a plain `match`.
        if !cycles.is_empty() && !heads_loop {
            return Ok(false);
        }
        for entry in ordered {
            let opens_at = if heads_loop && !reaches(entry.handler, block.id) {
                RegionStart::Block
            } else {
                RegionStart::Terminator
            };
            if opens_at != start
                || (start == RegionStart::Block
                    && self
                        .enumeration()
                        .is_some_and(|plan| plan.header == block.id))
                || entry.edges < 2
            {
                continue;
            }
            if self.emit_labelled_catch(block, start, entry, &edges, continuation, out)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The blocks that end the walk of a region opened at `root` under
    /// `continuation`.
    fn region_edges(
        &self,
        root: smelt_mir::BlockId,
        continuation: &Continuation<'_>,
    ) -> RegionEdges {
        let mut falls = self.flow.pending_joins();
        let mut jumps = self.flow.open_loop_boundaries();
        jumps.extend(self.flow.raising_catches());
        match continuation {
            Continuation::Block => {}
            Continuation::Region { stop, .. } => falls.push(*stop),
            Continuation::InLoop {
                continue_target,
                break_target,
                ..
            } => {
                jumps.push(*continue_target);
                jumps.extend(*break_target);
            }
            Continuation::Closure { active, stop, .. } => {
                falls.extend(*stop);
                jumps.extend(active.iter().copied());
                jumps.extend(
                    self.closure_loops
                        .borrow()
                        .iter()
                        .filter_map(|(_, _, exit_join, _)| *exit_join),
                );
            }
        }
        jumps.retain(|block| *block != root && !falls.contains(block));
        RegionEdges { falls, jumps }
    }

    /// The block the code after the `try` starts at: a block `J` such that
    /// the code from `root` and from the `catch` block on, up to `J`, is
    /// disjoint from the code after `J`, and leaves the region only through
    /// `J`, a jump, a `return` or a `throw`.
    ///
    /// Several blocks can qualify: the tail of a `try` body after its last
    /// throwing call, or the arm of an early `return`, can be moved out too.
    /// The one the source writes after the `try` is the block lowering
    /// allocates for it, before the `catch` block and every block of the
    /// `try` body; failing that, a block the `catch` block reaches as well, so
    /// that code is not written twice. Any choice runs the same blocks in the
    /// same order.
    ///
    /// `None` when there is none: the `try` or its `catch` runs to the end of
    /// the region around it, and everything up to that end goes inside.
    fn catch_region_end(
        &self,
        root: smelt_mir::BlockId,
        handler: smelt_mir::BlockId,
        edges: &RegionEdges,
        predecessors: &[Vec<smelt_mir::BlockId>],
    ) -> Option<smelt_mir::BlockId> {
        let mut candidates = Vec::new();
        let mut pending = vec![root];
        let mut queued = BlockIdSet::default();
        queued.insert(root);
        queued.insert(handler);
        while let Some(block) = pending.pop() {
            if block != root && self.closes_region(root, handler, block, edges, predecessors) {
                // Every later candidate lies behind this one.
                candidates.push(block);
                continue;
            }
            for next in self.successors_of(block) {
                if !edges.contains(next) && queued.insert(next) {
                    pending.push(next);
                }
            }
        }
        candidates.sort_by_key(|block| block.0);
        if let Some(first) = candidates.first().filter(|block| block.0 < handler.0) {
            return Some(*first);
        }
        let boundaries = edges.all();
        candidates.into_iter().find(|block| {
            self.block_reaches_target_avoiding(
                handler,
                *block,
                &boundaries,
                &mut BlockIdSet::default(),
            )
        })
    }

    /// Whether `end` separates the region from the code after it (see
    /// [`Self::catch_region_end`]).
    fn closes_region(
        &self,
        root: smelt_mir::BlockId,
        handler: smelt_mir::BlockId,
        end: smelt_mir::BlockId,
        edges: &RegionEdges,
        predecessors: &[Vec<smelt_mir::BlockId>],
    ) -> bool {
        // A block no walk below can put inside: one the entry does not reach,
        // and one only `end` leads to (`end` itself among them: a path from
        // the entry to `root` or `handler` that avoids `end`, then on to it,
        // would avoid `end` too). Entering a block one of them precedes fails
        // the last check, so the walk stops there instead of exploring the
        // code after a candidate that does not close the region.
        let tree = self.dominator_tree();
        let position = |block: smelt_mir::BlockId| usize::try_from(block.0).unwrap_or(usize::MAX);
        let by_dominance = [root, handler].iter().all(|start| {
            tree.reachable(position(*start)) && !tree.dominates(position(end), position(*start))
        });
        let mut inside = BlockIdSet::default();
        inside.insert(root);
        let mut pending = self.successors_of(root);
        pending.push(handler);
        while let Some(block) = pending.pop() {
            if block == end || edges.jumps.contains(&block) {
                continue;
            }
            if edges.falls.contains(&block) {
                return false;
            }
            if inside.insert(block) {
                if by_dominance && tree.entered_from_outside(position(block), position(end)) {
                    return false;
                }
                pending.extend(self.successors_of(block));
            }
        }
        inside.iter().all(|block| {
            *block == root
                || usize::try_from(block.0)
                    .ok()
                    .and_then(|index| predecessors.get(index))
                    .is_none_or(|list| list.iter().all(|from| inside.contains(from)))
        })
    }

    /// The locals bound by the code from `starts` up to `stops`. The
    /// statements of `skip` are not part of it, only its terminator is.
    fn bound_between(
        &self,
        starts: &[smelt_mir::BlockId],
        skip: Option<smelt_mir::BlockId>,
        stops: &[smelt_mir::BlockId],
    ) -> HashSet<LocalId> {
        let mut bound = HashSet::new();
        let mut visited = BlockIdSet::default();
        let mut pending = starts.to_vec();
        while let Some(block_id) = pending.pop() {
            if !visited.insert(block_id) {
                continue;
            }
            let Ok(block) = self.block(block_id) else {
                continue;
            };
            if Some(block_id) != skip {
                bound.extend(block.statements.iter().filter_map(Statement::defs));
            }
            let Some(terminator) = &block.terminator else {
                continue;
            };
            for edge in terminator.edges() {
                bound.extend(edge.defines);
                if !stops.contains(&edge.target) {
                    pending.push(edge.target);
                }
            }
        }
        bound
    }

    /// The locals the labelled block binds and the code outside the block
    /// that binds them reads: a local of the `try` body read by the `catch`
    /// block or after the region, and a local of the `catch` block read after
    /// the region. They are declared ahead of the labelled block, and
    /// assigned inside it.
    fn region_escapes(
        &self,
        root: smelt_mir::BlockId,
        start: RegionStart,
        handler: smelt_mir::BlockId,
        end: Option<smelt_mir::BlockId>,
        edges: &RegionEdges,
    ) -> HashSet<LocalId> {
        let live = self.live_locals();
        let mut after = edges.all();
        after.extend(end);
        let read_after = |local: &LocalId| after.iter().any(|block| live.at(*block, *local));
        let mut stops = after.clone();
        let in_catch = self.bound_between(&[handler], None, &stops);
        stops.push(handler);
        let skip = (start == RegionStart::Terminator).then_some(root);
        let in_try = self.bound_between(&[root], skip, &stops);
        in_try
            .into_iter()
            .filter(|local| live.at(handler, *local) || read_after(local))
            .chain(in_catch.into_iter().filter(read_after))
            .collect()
    }

    /// The locals read before they are written from each block on.
    fn live_locals(&self) -> &LiveLocals {
        self.caches
            .live_locals
            .get_or_init(|| LiveLocals::of(self.function))
    }

    /// The declarations the escaping locals need ahead of the labelled block,
    /// and the locals they declare; `None` when one of them has no
    /// declaration form.
    ///
    /// A local some path reads without binding it is seeded with its type's
    /// default, as `emit_mutable_local_preludes` seeds a predeclared one.
    fn escape_declarations(
        &self,
        root: smelt_mir::BlockId,
        escapes: &HashSet<LocalId>,
        boundaries: &[smelt_mir::BlockId],
        caught: Option<LocalId>,
    ) -> Result<Option<(String, Vec<LocalId>)>, EmitError> {
        let mut undeclared: Vec<LocalId> = escapes
            .iter()
            .copied()
            .filter(|local| !self.is_local_declared(*local))
            .collect();
        undeclared.sort_by_key(|local| local.0);
        let mut text = String::new();
        let mut declared = Vec::new();
        for local in undeclared {
            let name = self.local_name(local)?;
            if name == "_" {
                continue;
            }
            if self.local_uses_shared_capture_storage(local)
                || self.local_is_maybe_unbound(local)?
            {
                return Ok(None);
            }
            let ty = self.local_decl(local)?.ty;
            let seed = if self.live_locals().at(root, local) {
                if !self.has_plain_default_value(ty) {
                    return Ok(None);
                }
                format!(" = {}", self.local_default_value(local, ty)?.delimited())
            } else {
                String::new()
            };
            let mutability = if !seed.is_empty()
                || self.local_binding_needs_mut(local)
                || self.result_is_rebound(local, boundaries)
            {
                "mut "
            } else {
                ""
            };
            // An `unknown` `catch` binding is the exception payload: every
            // failing arm assigns it through a boundary adapter of the error
            // channel (`smelt_thrown_value`, `smelt_panic_error_value`), whose
            // type the declaration takes. It is the line a per-arm `let` of
            // the same value used to be, split in two.
            let annotation = if seed.is_empty()
                && caught == Some(local)
                && self.mir.types.get(ty) == Some(&Type::Unknown)
            {
                String::new()
            } else {
                format!(": {}", self.local_declaration_type(local, ty)?)
            };
            text.push_str(&format!("    let {mutability}{name}{annotation}{seed};\n"));
            declared.push(local);
        }
        Ok(Some((text, declared)))
    }

    /// Whether a call or `await` binding `local` runs again without leaving
    /// the region bounded by `boundaries`, so a declaration ahead of the
    /// region is assigned more than once.
    fn result_is_rebound(&self, local: LocalId, boundaries: &[smelt_mir::BlockId]) -> bool {
        let binders = self.caches.binding_terminators.get_or_init(|| {
            let mut binders: HashMap<LocalId, Vec<smelt_mir::BlockId>> = HashMap::new();
            for block in &self.function.blocks {
                if let Some(bound) = block.terminator.as_ref().and_then(Terminator::defs) {
                    binders.entry(bound).or_default().push(block.id);
                }
            }
            binders
        });
        binders
            .get(&local)
            .into_iter()
            .flatten()
            .filter(|block| self.on_cycle(**block))
            .any(|block| {
                self.successors_of(*block).into_iter().any(|next| {
                    self.block_reaches_target_avoiding(
                        next,
                        *block,
                        boundaries,
                        &mut BlockIdSet::default(),
                    )
                })
            })
    }

    /// Write the labelled block for `entry` and the code after it. `false`,
    /// with nothing written, when it cannot be opened here.
    fn emit_labelled_catch(
        &self,
        root: &BasicBlock,
        start: RegionStart,
        entry: CatchEntry,
        edges: &RegionEdges,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        let end = self.catch_region_end(root.id, entry.handler, edges, self.predecessors());
        let escapes = self.region_escapes(root.id, start, entry.handler, end, edges);
        let mut boundaries = edges.all();
        boundaries.extend(end);
        let Some((declarations, declared)) =
            self.escape_declarations(root.id, &escapes, &boundaries, entry.exception_local)?
        else {
            return Ok(false);
        };
        let mut text = declarations;
        let outer = self.declared_scope();
        for local in &declared {
            self.mark_local_declared(*local);
        }
        let emit = |buffer: &mut String| {
            self.emit_labelled_blocks(
                root,
                start,
                entry,
                end,
                escapes,
                edges,
                continuation,
                buffer,
            )
        };
        if let Some(join) = end
            && matches!(continuation, Continuation::InLoop { .. })
        {
            let mut buffered = String::new();
            if !self.loop_join_attempt(join, continuation, emit, &mut buffered)? {
                outer.close();
                return Ok(false);
            }
            text.push_str(&buffered);
        } else {
            emit(&mut text)?;
            if let Some(join) = end {
                self.emit_throwing_continuation_tail(join, continuation, &mut text)?;
            }
        }
        out.push_str(&text);
        outer.keep();
        Ok(true)
    }

    /// The `'smelt_catch_H: { 'smelt_try_H: { .. } .. }` text itself.
    #[expect(
        clippy::too_many_arguments,
        reason = "the region's two ends, its escaping locals and the walk around it"
    )]
    fn emit_labelled_blocks(
        &self,
        root: &BasicBlock,
        start: RegionStart,
        entry: CatchEntry,
        end: Option<smelt_mir::BlockId>,
        escapes: HashSet<LocalId>,
        edges: &RegionEdges,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let no_visits = BlockIdSet::default();
        let inner = match (continuation, end) {
            (Continuation::Block, Some(stop)) => Continuation::Region {
                stop,
                visited: &no_visits,
            },
            (Continuation::Block, None) => Continuation::Block,
            (Continuation::Region { stop, visited }, _) => Continuation::Region {
                stop: end.unwrap_or(*stop),
                visited,
            },
            (Continuation::Closure { active, stop, .. }, _) => Continuation::Closure {
                active,
                stop: end.or(*stop),
                // Text follows the `try` body, so its returns are explicit.
                in_loop: true,
            },
            // The join is registered as a pending loop-body join.
            (
                Continuation::InLoop {
                    continue_target,
                    break_target,
                    visited,
                },
                _,
            ) => Continuation::InLoop {
                continue_target: *continue_target,
                break_target: *break_target,
                visited,
            },
        };
        let scope = self.declared_scope();
        let region = self.flow.open_catch(entry.handler, escapes);
        let mut body = String::new();
        self.emit_region_start(root, start, &inner, &mut body)?;
        // The `try` body falls out of its block where the walk ends without a
        // jump; it must then step over the `catch` block.
        // Under a loop continuation the loop's back edge is written as
        // `continue` (`innermost_continue`), a jump like the open loops'
        // boundaries in `edges.jumps`, so it is not an end.
        let mut ends = edges.falls.clone();
        ends.extend(end);
        let mut avoid: Vec<smelt_mir::BlockId> = edges
            .jumps
            .iter()
            .copied()
            .filter(|jump| !ends.contains(jump))
            .collect();
        avoid.push(entry.handler);
        if let Continuation::InLoop {
            continue_target, ..
        } = continuation
        {
            avoid.push(*continue_target);
        }
        // Whether the body can run to its end is a fact of the control-flow
        // graph, never of the text written for it: a path from the root to
        // one of `ends` that meets no jump and not the `catch` block.
        let falls = self.successors_of(root.id).into_iter().any(|successor| {
            ends.iter().any(|target| {
                self.block_reaches_target_avoiding(
                    successor,
                    *target,
                    &avoid,
                    &mut BlockIdSet::default(),
                )
            })
        });
        region.leave_try(falls);
        scope.reset();
        let mut handler = String::new();
        self.emit_continuation(entry.handler, &inner, &mut handler)?;
        let handler_flow = self.flow.last_flow();
        scope.close();
        drop(region);
        let try_label = flow_state::try_label(entry.handler);
        let catch_label = flow_state::catch_label(entry.handler);
        // An empty `catch` block has nothing to step over.
        let steps_over = falls && !handler.trim().is_empty();
        if steps_over {
            out.push_str(&format!("    {catch_label}: {{\n"));
        }
        out.push_str(&format!("    {try_label}: {{\n{body}"));
        if steps_over {
            out.push_str(&format!("    break {catch_label};\n"));
        }
        out.push_str("    }\n");
        out.push_str(&handler);
        if steps_over {
            out.push_str("    }\n");
        }
        self.flow
            .record(Flow::from_diverges(handler_flow.diverges() && !falls));
        Ok(())
    }

    /// Emit the region's first block under `continuation`: whole, or only its
    /// terminator.
    fn emit_region_start(
        &self,
        root: &BasicBlock,
        start: RegionStart,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if start == RegionStart::Block {
            return self.emit_continuation(root.id, continuation, out);
        }
        match continuation {
            Continuation::Block => self.emit_block_terminator(root, out),
            Continuation::Region { stop, visited } => self.emit_until_goto_terminator(
                root,
                *stop,
                control_flow::RegionExit::Join,
                out,
                &mut (*visited).clone(),
            ),
            Continuation::InLoop {
                continue_target,
                break_target,
                visited,
            } => self.emit_loop_branch_terminator(
                root,
                *continue_target,
                *break_target,
                out,
                &mut (*visited).clone(),
            ),
            Continuation::Closure {
                active,
                stop,
                in_loop,
            } => {
                let Some(terminator) = &root.terminator else {
                    return Err(EmitError::new("closure basic block has no terminator"));
                };
                self.emit_closure_terminator(
                    root,
                    terminator,
                    out,
                    &mut active.to_vec(),
                    *stop,
                    *in_loop,
                )
            }
        }
    }

    /// Emit a switch one of whose arms only raises into an open `catch` block
    /// (`if (bad) throw ..` inside a `try`) as `if bad { ..; break 'try; }`
    /// followed by the other arm, and answer whether it was one.
    ///
    /// The arm leaves through its own jump, so the other one is the code after
    /// the `if`. The join rules would look for the arms' meeting point past
    /// the `catch` block and nest the rest of the `try` body in an `else`.
    pub(super) fn emit_raising_switch(
        &self,
        block: &BasicBlock,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        let Some(Terminator::Switch {
            cond,
            then_block,
            else_block,
        }) = &block.terminator
        else {
            return Ok(false);
        };
        let raises = |arm: smelt_mir::BlockId| {
            self.block(arm).is_ok_and(|found| {
                matches!(&found.terminator, Some(Terminator::Goto(target))
                    if self.flow.catch_is_open(*target))
            })
        };
        let (raising, other, negated) = if raises(*then_block) {
            (*then_block, *else_block, false)
        } else if raises(*else_block) {
            (*else_block, *then_block, true)
        } else {
            return Ok(false);
        };
        let cond_text = self.truthy_operand_expr(cond)?;
        let scope = self.declared_scope();
        out.push_str(&if negated {
            format!("    if !({}) {{\n", cond_text.delimited())
        } else {
            format!("    if {} {{\n", cond_text.delimited())
        });
        for statement in &self.block(raising)?.statements {
            self.emit_statement(statement, out)?;
        }
        if let Some(Terminator::Goto(handler)) = &self.block(raising)?.terminator {
            self.emit_open_catch_jump(*handler, out);
        }
        out.push_str("    }\n");
        scope.close();
        self.emit_continuation(other, continuation, out)?;
        Ok(true)
    }

    /// Write `break 'smelt_try_H;` when `target` is the `catch` block of an
    /// open region, and answer whether it was.
    pub(super) fn emit_open_catch_jump(
        &self,
        target: smelt_mir::BlockId,
        out: &mut String,
    ) -> bool {
        if !self.flow.catch_is_open(target) {
            return false;
        }
        out.push_str(&format!("    break {};\n", flow_state::try_label(target)));
        self.flow.record(Flow::Diverges);
        true
    }
}
