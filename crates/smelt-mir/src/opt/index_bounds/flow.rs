//! The fixpoint over one body's control-flow graph, and the site queries.
//!
//! States are [`Facts`] conjunctions (absent = no run reaches the point yet).
//! At a merge the state is the *weak join*: the rows of any incoming state
//! that every incoming state implies, each implication certified by the
//! [`Oracle`]. At a loop head (the target of a retreating edge in reverse
//! post-order; every cycle has one) the candidate rows are fixed the first time
//! the head is reached, and every later round keeps only the candidates every
//! incoming state still implies (Houdini): the candidate set only shrinks, so
//! the iteration terminates, and its final state is inductive because the last
//! round re-certified every kept row against every incoming edge.
//!
//! A block an exception handler enters starts from "nothing known" (a throw
//! can leave its block between statements). A block no edge reaches keeps no
//! state, and no site in it is marked.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::oracle::{Certificate, Oracle};
use super::rows::{Facts, Row};
use super::transfer::Vars;
use crate::{BasicBlock, BlockId, Operand, Place, Rvalue, Statement, Terminator};

/// Rounds before a body that has not converged is given up (no site marked).
const MAX_ROUNDS: usize = 40;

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

/// A statement (or, with `statement: None`, the terminator) of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Position {
    /// Block index.
    pub(super) block: usize,
    /// Statement index, or `None` for the terminator.
    pub(super) statement: Option<usize>,
}

/// Where a proven read sits: its position and its ordinal among the index
/// reads that position visits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct SiteKey {
    /// The statement or terminator.
    pub(super) position: Position,
    /// Ordinal of the `Place::Index` operand within that position.
    pub(super) ordinal: usize,
}

/// A proven read and the two certificates proving it.
#[derive(Debug, Clone)]
pub(super) struct SiteFact {
    /// Where the read is.
    pub(super) key: SiteKey,
    /// `-index <= 0`.
    pub(super) lower: Certificate,
    /// `index - len <= -1`.
    pub(super) upper: Certificate,
}

/// Result of analysing one body.
#[derive(Debug, Default)]
pub(super) struct BodyOutcome {
    /// List index reads with an integer index (the candidates).
    pub(super) sites: usize,
    /// The ones proven in bounds.
    pub(super) proven: Vec<SiteFact>,
    /// Whether the fixpoint gave up.
    pub(super) gave_up: bool,
}

/// The analysis of one body.
pub(super) struct Flow<'body, 'oracle, 'axioms> {
    /// The body's blocks.
    blocks: &'body [BasicBlock],
    /// Tracked variables and the transfer functions.
    vars: &'body Vars,
    /// The certified implication oracle.
    oracle: &'oracle mut Oracle<'axioms>,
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

impl<'body, 'oracle, 'axioms> Flow<'body, 'oracle, 'axioms> {
    /// An analysis of `blocks`.
    pub(super) const fn new(
        blocks: &'body [BasicBlock],
        vars: &'body Vars,
        oracle: &'oracle mut Oracle<'axioms>,
    ) -> Self {
        Self {
            blocks,
            vars,
            oracle,
        }
    }

    /// Runs the fixpoint from `entry` and queries every list index read.
    pub(super) fn run(mut self, entry: BlockId) -> BodyOutcome {
        let order = reverse_post_order(self.blocks, slot(entry));
        let Some(states) = self.solve(&order, slot(entry)) else {
            return BodyOutcome {
                sites: self.count_sites(&order),
                proven: Vec::new(),
                gave_up: true,
            };
        };
        let mut outcome = BodyOutcome::default();
        for block in &order {
            if let Some(state) = states.get(block) {
                self.query_block(*block, state.clone(), &mut outcome);
            }
        }
        outcome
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
            let Some(terminator) = self
                .blocks
                .get(*block)
                .and_then(|data| data.terminator.as_ref())
            else {
                continue;
            };
            if let Terminator::Call {
                unwind: Some(handler),
                ..
            }
            | Terminator::Await {
                unwind: Some(handler),
                ..
            } = terminator
            {
                graph.handlers.insert(slot(handler.catch_block));
            }
            for target in terminator.successors().into_iter().map(slot) {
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

    /// Entry state of every reached block, or `None` when the iteration did
    /// not converge.
    fn solve(&mut self, order: &[usize], entry: usize) -> Option<States> {
        let graph = self.graph(order);
        let mut states = States::new();
        let mut edges = EdgeStates::new();
        for _ in 0..MAX_ROUNDS {
            let mut changed = false;
            for block in order {
                let next = if *block == entry || graph.handlers.contains(block) {
                    Some(Facts::default())
                } else {
                    let incoming: Vec<&Facts> = graph
                        .predecessors
                        .get(block)
                        .into_iter()
                        .flatten()
                        .filter_map(|pred| edges.get(&(*pred, *block)).and_then(Option::as_ref))
                        .collect();
                    if graph.heads.contains(block) {
                        self.houdini(states.get(block), &incoming)
                    } else {
                        self.weak_join(&incoming)
                    }
                };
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
                return Some(states);
            }
        }
        None
    }

    /// The rows of `incoming` states that every one of them implies.
    fn weak_join(&mut self, incoming: &[&Facts]) -> Option<Facts> {
        match incoming {
            [] => None,
            [single] => Some((*single).clone()),
            _ => {
                let candidates: BTreeSet<Row> = incoming
                    .iter()
                    .flat_map(|facts| facts.rows.iter().cloned())
                    .collect();
                Some(self.keep_implied(candidates, incoming))
            }
        }
    }

    /// The loop-head state: on first reach the weak join's candidates, later
    /// the earlier rows every incoming state still implies.
    fn houdini(&mut self, earlier: Option<&Facts>, incoming: &[&Facts]) -> Option<Facts> {
        match earlier {
            None => self.weak_join(incoming),
            Some(_) if incoming.is_empty() => None,
            Some(kept) => Some(self.keep_implied(kept.rows.clone(), incoming)),
        }
    }

    /// The candidates implied (certified) by every incoming state.
    fn keep_implied(&mut self, candidates: BTreeSet<Row>, incoming: &[&Facts]) -> Facts {
        let mut kept = Facts::default();
        for row in candidates {
            if incoming
                .iter()
                .all(|facts| self.oracle.implies(facts, &row))
            {
                // A row implied by satisfiable states is itself satisfiable.
                let _ = kept.add(row);
            }
        }
        kept
    }

    /// The state along each outgoing edge of `block` (`None`: no run takes it).
    fn edge_states(&self, block: usize, entry: &Facts) -> Successors {
        let Some(data) = self.blocks.get(block) else {
            return Vec::new();
        };
        let Some(terminator) = &data.terminator else {
            return Vec::new();
        };
        let mut exit = Some(entry.clone());
        for statement in &data.statements {
            exit =
                exit.and_then(|mut facts| self.vars.apply(statement, &mut facts).then_some(facts));
        }
        exit = exit.and_then(|mut facts| {
            self.vars
                .apply_terminator(terminator, &mut facts)
                .then_some(facts)
        });
        if let Terminator::Switch {
            cond,
            then_block,
            else_block,
        } = terminator
            && then_block != else_block
        {
            let refine = |sense: bool| {
                exit.clone().and_then(|mut facts| {
                    self.vars
                        .guard_rows(data, cond, sense)
                        .into_iter()
                        .all(|row| facts.add(row))
                        .then_some(facts)
                })
            };
            return vec![
                (slot(*then_block), refine(true)),
                (slot(*else_block), refine(false)),
            ];
        }
        let mut targets: Vec<usize> = terminator.successors().into_iter().map(slot).collect();
        targets.dedup();
        targets
            .into_iter()
            .map(|target| (target, exit.clone()))
            .collect()
    }

    /// Queries every list index read of `block`, replaying it from `state`.
    fn query_block(&mut self, block: usize, mut state: Facts, outcome: &mut BodyOutcome) {
        let Some(data) = self.blocks.get(block) else {
            return;
        };
        for (index, statement) in data.statements.iter().enumerate() {
            // Reads inside a fused dictionary update run while its entry is
            // held, after its own key evaluation: left unmarked.
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                statement
            {
                let mut reads = Vec::new();
                value.reads(|operand| reads.push(operand.clone()));
                let position = Position {
                    block,
                    statement: Some(index),
                };
                self.query_reads(position, &reads, &state, outcome);
            }
            if !self.vars.apply(statement, &mut state) {
                return;
            }
        }
        if let Some(terminator) = &data.terminator {
            let mut reads = Vec::new();
            terminator.reads(|operand| reads.push(operand.clone()));
            let position = Position {
                block,
                statement: None,
            };
            self.query_reads(position, &reads, &state, outcome);
        }
    }

    /// Queries the index reads among `reads` (one position's operands, in visit order).
    fn query_reads(
        &mut self,
        position: Position,
        reads: &[Operand],
        state: &Facts,
        outcome: &mut BodyOutcome,
    ) {
        let index_reads = reads.iter().filter_map(|operand| match operand.place() {
            Some(Place::Index { base, index, .. }) => Some((*base, index)),
            Some(Place::Local(_) | Place::Field { .. } | Place::Global { .. }) | None => None,
        });
        for (ordinal, (base, index)) in index_reads.enumerate() {
            let (Some(len), Some(at)) = (
                self.vars.len(base),
                index.local().and_then(|local| self.vars.int(local)),
            ) else {
                continue;
            };
            outcome.sites = outcome.sites.saturating_add(1);
            let (Some(lower_goal), Some(upper_goal)) =
                (Row::new([(at, -1)], 0), Row::new([(at, 1), (len, -1)], -1))
            else {
                continue;
            };
            let Some(lower) = self.oracle.certified_fact(state, &lower_goal) else {
                continue;
            };
            let Some(upper) = self.oracle.certified_fact(state, &upper_goal) else {
                continue;
            };
            outcome.proven.push(SiteFact {
                key: SiteKey { position, ordinal },
                lower,
                upper,
            });
        }
    }

    /// The candidate sites of a body that gave up (for the report only).
    fn count_sites(&self, order: &[usize]) -> usize {
        let mut sites: usize = 0;
        let mut count = |operand: &Operand| {
            if let Some(Place::Index { base, index, .. }) = operand.place()
                && self.vars.len(*base).is_some()
                && index
                    .local()
                    .and_then(|local| self.vars.int(local))
                    .is_some()
            {
                sites = sites.saturating_add(1);
            }
        };
        for data in order.iter().filter_map(|block| self.blocks.get(*block)) {
            for statement in &data.statements {
                if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                    statement
                {
                    value.reads(&mut count);
                }
            }
            if let Some(terminator) = &data.terminator {
                terminator.reads(&mut count);
            }
        }
        sites
    }
}

/// Marks the proven reads of a body `ProvenInBounds`, visiting positions in
/// the same order [`Flow::query_block`] numbered them.
pub(super) fn mark(blocks: &mut [BasicBlock], facts: &[SiteFact]) {
    let keys: HashSet<SiteKey> = facts.iter().map(|fact| fact.key).collect();
    for (block, data) in blocks.iter_mut().enumerate() {
        for (index, statement) in data.statements.iter_mut().enumerate() {
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                statement
            {
                let position = Position {
                    block,
                    statement: Some(index),
                };
                mark_reads(value, &keys, position);
            }
        }
        if let Some(terminator) = &mut data.terminator {
            let position = Position {
                block,
                statement: None,
            };
            let mut ordinal = 0;
            terminator.reads_mut(|operand| mark_operand(operand, &keys, position, &mut ordinal));
        }
    }
}

/// Marks the index reads of one rvalue.
fn mark_reads(value: &mut Rvalue, keys: &HashSet<SiteKey>, position: Position) {
    let mut ordinal = 0;
    value.reads_mut(|operand| mark_operand(operand, keys, position, &mut ordinal));
}

/// Marks one operand if its key is proven; advances the ordinal on every index read.
fn mark_operand(
    operand: &mut Operand,
    keys: &HashSet<SiteKey>,
    position: Position,
    ordinal: &mut usize,
) {
    if let Operand::Copy(Place::Index { bounds, .. }) | Operand::Move(Place::Index { bounds, .. }) =
        operand
    {
        let key = SiteKey {
            position,
            ordinal: *ordinal,
        };
        *ordinal = ordinal.saturating_add(1);
        if keys.contains(&key) {
            *bounds = crate::IndexBounds::ProvenInBounds;
        }
    }
}

/// Reverse post-order of the blocks reachable from `entry`.
fn reverse_post_order(blocks: &[BasicBlock], entry: usize) -> Vec<usize> {
    let mut order = Vec::new();
    let mut visited: HashSet<usize> = HashSet::new();
    let mut stack = vec![(entry, false)];
    while let Some((block, expanded)) = stack.pop() {
        if expanded {
            order.push(block);
            continue;
        }
        let Some(data) = blocks.get(block) else {
            continue;
        };
        if !visited.insert(block) {
            continue;
        }
        stack.push((block, true));
        if let Some(terminator) = &data.terminator {
            for target in terminator.successors().into_iter().rev().map(slot) {
                if target < blocks.len() && !visited.contains(&target) {
                    stack.push((target, false));
                }
            }
        }
    }
    order.reverse();
    order
}
