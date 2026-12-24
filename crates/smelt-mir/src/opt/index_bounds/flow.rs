//! The fixpoint over one body's control-flow graph, and the marking of the reads
//! and stores.
//!
//! A state is the [`Facts`] at a point (absent = no run reaches it yet). At a
//! merge the state is what every incoming state gives. At a loop head (the
//! target of a retreating edge in reverse post-order; every cycle has one) a
//! fact an incoming state breaks is weakened to the next of [`THRESHOLDS`], or
//! dropped. Each fact weakens a bounded number of times, so the iteration ends,
//! and its last round checked every fact against every incoming edge, so what is
//! left holds on every iteration of the loop (`Flow` in `proofs/src`).
//!
//! A block an exception handler enters starts from "nothing known" (a throw
//! can leave its block between statements). A block no edge reaches keeps no
//! state, and nothing in it is marked.

use std::collections::{HashMap, HashSet};

use super::transfer::{Exit, Facts, Vars};
use crate::{BasicBlock, BlockId, IndexBounds, Place, Statement, Terminator};

/// Rounds before a body that has not settled is given up (nothing marked).
const MAX_ROUNDS: usize = 40;

/// What a loop head tries before it drops a bound: the two that an index read
/// asks for, `index - len <= -1` and `0 - index <= 0`.
const THRESHOLDS: [i64; 2] = [-1, 0];

/// Entry state per reached block.
type States = HashMap<usize, Facts>;

/// State along each edge `(from, to)`; `None` when no run takes it.
type EdgeStates = HashMap<(usize, usize), Option<Facts>>;

/// The state along each outgoing edge of one block.
type Successors = Vec<(usize, Option<Facts>)>;

/// The position of a block in the body's block list.
fn slot(id: BlockId) -> usize {
    usize::try_from(id.0).unwrap_or(usize::MAX)
}

/// The analysis of one body.
pub(super) struct Flow<'body> {
    /// The body's blocks.
    blocks: &'body [BasicBlock],
    /// Tracked variables and the transfer functions.
    vars: &'body Vars,
}

/// The shape of the control-flow graph the fixpoint needs.
#[derive(Default)]
struct Graph {
    /// Predecessors of each reached block.
    predecessors: HashMap<usize, Vec<usize>>,
    /// Targets of retreating edges.
    heads: HashSet<usize>,
    /// Blocks an exception handler enters.
    handlers: HashSet<usize>,
}

impl<'body> Flow<'body> {
    /// An analysis of `blocks`.
    pub(super) const fn new(blocks: &'body [BasicBlock], vars: &'body Vars) -> Self {
        Self { blocks, vars }
    }

    /// The predecessors, loop heads and handler entries of the reached blocks.
    fn graph(&self, order: &[usize]) -> Graph {
        let position: HashMap<usize, usize> = order
            .iter()
            .enumerate()
            .map(|(at, block)| (*block, at))
            .collect();
        let mut graph = Graph::default();
        for (at, block) in order.iter().enumerate() {
            if let Some(
                Terminator::Call {
                    unwind: Some(handler),
                    ..
                }
                | Terminator::Await {
                    unwind: Some(handler),
                    ..
                },
            ) = self
                .blocks
                .get(*block)
                .and_then(|data| data.terminator.as_ref())
            {
                graph.handlers.insert(slot(handler.catch_block));
            }
            for target in self.targets(*block) {
                let preds = graph.predecessors.entry(target).or_default();
                if !preds.contains(block) {
                    preds.push(*block);
                }
                if position
                    .get(&target)
                    .is_some_and(|target_at| *target_at <= at)
                {
                    graph.heads.insert(target);
                }
            }
        }
        graph
    }

    /// Entry state of every block a run can reach from `entry`; none when the
    /// iteration did not settle.
    pub(super) fn solve(&self, entry: BlockId) -> States {
        let first = slot(entry);
        let order = self.reverse_post_order(first);
        let graph = self.graph(&order);
        let mut states = States::new();
        // What each loop head still claims, not closed; see `Zone::widen`.
        let mut claims = States::new();
        let mut edges = EdgeStates::new();
        for _ in 0..MAX_ROUNDS {
            let mut changed = false;
            for block in &order {
                let mut next = if *block == first || graph.handlers.contains(block) {
                    Some(self.vars.anything())
                } else {
                    graph
                        .predecessors
                        .get(block)
                        .into_iter()
                        .flatten()
                        .filter_map(|pred| edges.get(&(*pred, *block))?.clone())
                        .reduce(|left, right| left.merge(&right))
                };
                if graph.heads.contains(block)
                    && let Some(incoming) = next
                {
                    let claim = match claims.get(block) {
                        Some(earlier) => earlier.widen(&incoming, &THRESHOLDS),
                        None => incoming,
                    };
                    changed |= claims.get(block) != Some(&claim);
                    next = claim.closed();
                    claims.insert(*block, claim);
                }
                if next.as_ref() != states.get(block) {
                    changed = true;
                    match next {
                        Some(state) => states.insert(*block, state),
                        None => states.remove(block),
                    };
                }
                if let Some(state) = states.get(block) {
                    for (target, out) in self.edge_states(*block, state) {
                        edges.insert((*block, target), out);
                    }
                }
            }
            if !changed {
                return states;
            }
        }
        States::new()
    }

    /// The state along each outgoing edge of `block` (`None`: no run takes it).
    fn edge_states(&self, block: usize, entry: &Facts) -> Successors {
        let Some(data) = self.blocks.get(block) else {
            return Vec::new();
        };
        let Some(terminator) = &data.terminator else {
            return Vec::new();
        };
        let mut facts = entry.clone();
        let reached = data
            .statements
            .iter()
            .try_for_each(|statement| self.vars.apply(statement, &mut facts))
            .and_then(|()| self.vars.apply_terminator(terminator, &mut facts));
        let exit = reached.is_ok().then_some(facts);
        self.vars
            .exits(self.blocks, data)
            .into_iter()
            .map(|Exit { target, test }| {
                let refined = exit.clone().and_then(|mut state| {
                    let possible = test.map_or(Ok(()), |(cond, sense)| {
                        self.vars.apply_guard(data, cond, sense, &mut state)
                    });
                    possible.is_ok().then_some(state)
                });
                (slot(target), refined)
            })
            .collect()
    }

    /// The blocks that the edges out of `block` enter.
    fn targets(&self, block: usize) -> Vec<usize> {
        self.blocks.get(block).map_or_else(Vec::new, |data| {
            self.vars
                .exits(self.blocks, data)
                .into_iter()
                .map(|exit| slot(exit.target))
                .collect()
        })
    }

    /// Reverse post-order of the blocks reachable from `entry`.
    fn reverse_post_order(&self, entry: usize) -> Vec<usize> {
        let mut order = Vec::new();
        let mut visited: HashSet<usize> = HashSet::new();
        let mut stack = vec![(entry, false)];
        while let Some((block, expanded)) = stack.pop() {
            if expanded {
                order.push(block);
                continue;
            }
            if block >= self.blocks.len() || !visited.insert(block) {
                continue;
            }
            stack.push((block, true));
            for target in self.targets(block).into_iter().rev() {
                if !visited.contains(&target) {
                    stack.push((target, false));
                }
            }
        }
        order.reverse();
        order
    }
}

/// Marks the reads and stores of `blocks` that `states` prove in bounds. Returns whether
/// there was one.
pub(super) fn mark(blocks: &mut [BasicBlock], vars: &Vars, states: &States) -> bool {
    let mut marked = false;
    for (block, data) in blocks.iter_mut().enumerate() {
        if let Some(state) = states.get(&block) {
            marked |= mark_block(data, vars, state.clone());
        }
    }
    marked
}

/// [`mark`] for one block, replaying it from its entry state.
fn mark_block(block: &mut BasicBlock, vars: &Vars, mut facts: Facts) -> bool {
    let mut marked = false;
    let mut mark = |place: &mut Place, known: &Facts| marked |= mark_place(place, vars, known);
    for statement in &mut block.statements {
        // Reads inside a fused dictionary update run while its entry is held,
        // after its own key evaluation: left unmarked.
        if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } = statement {
            value.reads_mut(|operand| {
                if let Some(place) = operand.place_mut() {
                    mark(place, &facts);
                }
            });
        }
        if vars.evaluate(statement, &mut facts).is_err() {
            return marked;
        }
        // A store asks after its value is computed, which may resize the list.
        if let Statement::AssignPlace { place, .. } = statement {
            mark(place, &facts);
        }
        if vars.store(statement, &mut facts).is_err() {
            return marked;
        }
    }
    if let Some(terminator) = &mut block.terminator {
        terminator.reads_mut(|operand| {
            if let Some(place) = operand.place_mut() {
                mark(place, &facts);
            }
        });
    }
    marked
}

/// Marks the element `place`, read or stored into, and a read that computes its
/// index (`xs[ys[i]]`), when `facts` prove it in bounds. Answers whether it
/// marked any.
fn mark_place(place: &mut Place, vars: &Vars, facts: &Facts) -> bool {
    let Place::Index {
        base,
        index,
        bounds,
        ..
    } = place
    else {
        return false;
    };
    let nested = index
        .place_mut()
        .is_some_and(|read| mark_place(read, vars, facts));
    if !vars.proves(facts, *base, index) {
        return nested;
    }
    *bounds = IndexBounds::ProvenInBounds;
    true
}
