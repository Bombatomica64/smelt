//! The fixpoint over one body's control-flow graph, and the site queries.
//!
//! States are [`Facts`] conjunctions (`None` = no run reaches the point yet).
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

use std::collections::{HashMap, HashSet};

use super::oracle::{Certificate, Oracle};
use super::rows::{Facts, Row};
use super::transfer::Vars;
use crate::{BasicBlock, BlockId, Operand, Place, Rvalue, Statement, Terminator};

/// Rounds before a body that has not converged is given up (no site marked).
const MAX_ROUNDS: usize = 40;

/// Where a proven read sits: block, statement (or the terminator), and its
/// ordinal among the index reads that position visits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct SiteKey {
    /// Block index.
    pub(super) block: usize,
    /// Statement index, or `None` for the terminator.
    pub(super) statement: Option<usize>,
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
        let order = reverse_post_order(self.blocks, entry.0 as usize);
        let Some(states) = self.solve(&order, entry.0 as usize) else {
            return BodyOutcome {
                sites: self.count_sites(&order),
                proven: Vec::new(),
                gave_up: true,
            };
        };
        let mut outcome = BodyOutcome::default();
        for &block in &order {
            if let Some(state) = &states[block] {
                self.query_block(block, state.clone(), &mut outcome);
            }
        }
        outcome
    }

    /// Entry state of every block, or `None` when the iteration did not converge.
    fn solve(&mut self, order: &[usize], entry: usize) -> Option<Vec<Option<Facts>>> {
        let position: HashMap<usize, usize> =
            order.iter().enumerate().map(|(at, block)| (*block, at)).collect();
        let mut predecessors: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut heads: HashSet<usize> = HashSet::new();
        let mut handlers: HashSet<usize> = HashSet::new();
        for &block in order {
            let Some(terminator) = &self.blocks[block].terminator else { continue };
            if let Terminator::Call { unwind: Some(handler), .. }
            | Terminator::Await { unwind: Some(handler), .. } = terminator
            {
                handlers.insert(handler.catch_block.0 as usize);
            }
            for successor in terminator.successors() {
                let successor = successor.0 as usize;
                let preds = predecessors.entry(successor).or_default();
                if !preds.contains(&block) {
                    preds.push(block);
                }
                if position.get(&successor).is_some_and(|at| *at <= position[&block]) {
                    heads.insert(successor);
                }
            }
        }
        let mut states: Vec<Option<Facts>> = vec![None; self.blocks.len()];
        let mut edges: HashMap<(usize, usize), Option<Facts>> = HashMap::new();
        for _ in 0..MAX_ROUNDS {
            let mut changed = false;
            for &block in order {
                let next = if block == entry || handlers.contains(&block) {
                    Some(Facts::default())
                } else {
                    let incoming: Vec<&Facts> = predecessors
                        .get(&block)
                        .into_iter()
                        .flatten()
                        .filter_map(|pred| edges.get(&(*pred, block)).and_then(Option::as_ref))
                        .collect();
                    if heads.contains(&block) {
                        self.houdini(states[block].as_ref(), &incoming)
                    } else {
                        self.weak_join(&incoming)
                    }
                };
                if next != states[block] {
                    changed = true;
                    states[block] = next;
                }
                if let Some(state) = &states[block] {
                    for (successor, out) in self.edge_states(block, state) {
                        edges.insert((block, successor), out);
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
                let candidates: Vec<Row> = incoming
                    .iter()
                    .flat_map(|facts| facts.rows.iter().cloned())
                    .collect::<std::collections::BTreeSet<Row>>()
                    .into_iter()
                    .collect();
                Some(self.keep_implied(candidates, incoming))
            }
        }
    }

    /// The loop-head state: on first reach the weak join's candidates, later
    /// the previous rows every incoming state still implies.
    fn houdini(&mut self, previous: Option<&Facts>, incoming: &[&Facts]) -> Option<Facts> {
        match previous {
            None => self.weak_join(incoming),
            Some(previous) => {
                if incoming.is_empty() {
                    return None;
                }
                let candidates: Vec<Row> = previous.rows.iter().cloned().collect();
                Some(self.keep_implied(candidates, incoming))
            }
        }
    }

    /// The candidates implied (certified) by every incoming state.
    fn keep_implied(&mut self, candidates: Vec<Row>, incoming: &[&Facts]) -> Facts {
        let mut kept = Facts::default();
        for row in candidates {
            if incoming.iter().all(|facts| self.oracle.implies(facts, &row)) {
                // A row implied by satisfiable states is itself satisfiable.
                let _ = kept.add(row);
            }
        }
        kept
    }

    /// The state along each outgoing edge of `block` (`None`: no run takes it).
    fn edge_states(&self, block: usize, entry: &Facts) -> Vec<(usize, Option<Facts>)> {
        let data = &self.blocks[block];
        let Some(terminator) = &data.terminator else {
            return Vec::new();
        };
        let mut exit = Some(entry.clone());
        for statement in &data.statements {
            exit = exit.and_then(|mut facts| self.vars.apply(statement, &mut facts).then_some(facts));
        }
        exit = exit.and_then(|mut facts| {
            self.vars.apply_terminator(terminator, &mut facts).then_some(facts)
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
                (then_block.0 as usize, refine(true)),
                (else_block.0 as usize, refine(false)),
            ];
        }
        let mut successors: Vec<usize> =
            terminator.successors().into_iter().map(|id| id.0 as usize).collect();
        successors.dedup();
        successors.into_iter().map(|successor| (successor, exit.clone())).collect()
    }

    /// Queries every list index read of `block`, replaying it from `state`.
    fn query_block(&mut self, block: usize, mut state: Facts, outcome: &mut BodyOutcome) {
        let data = &self.blocks[block];
        for (index, statement) in data.statements.iter().enumerate() {
            // Reads inside a fused dictionary update run while its entry is
            // held, after its own key evaluation: left unmarked.
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } = statement {
                let mut reads = Vec::new();
                value.reads(|operand| reads.push(operand.clone()));
                self.query_reads(block, Some(index), &reads, &state, outcome);
            }
            if !self.vars.apply(statement, &mut state) {
                return;
            }
        }
        if let Some(terminator) = &data.terminator {
            let mut reads = Vec::new();
            terminator.reads(|operand| reads.push(operand.clone()));
            self.query_reads(block, None, &reads, &state, outcome);
        }
    }

    /// Queries the index reads among `reads` (one position's operands, in visit order).
    fn query_reads(
        &mut self,
        block: usize,
        statement: Option<usize>,
        reads: &[Operand],
        state: &Facts,
        outcome: &mut BodyOutcome,
    ) {
        let mut ordinal = 0;
        for operand in reads {
            let Some(Place::Index { base, index, .. }) = operand.place() else {
                continue;
            };
            let key = SiteKey {
                block,
                statement,
                ordinal,
            };
            ordinal += 1;
            let (Some(len), Some(at)) = (
                self.vars.len(*base),
                index.local().and_then(|local| self.vars.int(local)),
            ) else {
                continue;
            };
            outcome.sites += 1;
            let (Some(lower), Some(upper)) = (Row::new([(at, -1)], 0), Row::new([(at, 1), (len, -1)], -1))
            else {
                continue;
            };
            let Some(lower) = self.oracle.certified_fact(state, &lower) else { continue };
            let Some(upper) = self.oracle.certified_fact(state, &upper) else { continue };
            outcome.proven.push(SiteFact { key, lower, upper });
        }
    }

    /// The candidate sites of a body that gave up (for the report only).
    fn count_sites(&self, order: &[usize]) -> usize {
        let mut sites = 0;
        let mut count = |operand: &Operand| {
            if let Some(Place::Index { base, index, .. }) = operand.place()
                && self.vars.len(*base).is_some()
                && index.local().and_then(|local| self.vars.int(local)).is_some()
            {
                sites += 1;
            }
        };
        for &block in order {
            for statement in &self.blocks[block].statements {
                if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } = statement {
                    value.reads(&mut count);
                }
            }
            if let Some(terminator) = &self.blocks[block].terminator {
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
    for (block_index, block) in blocks.iter_mut().enumerate() {
        for (index, statement) in block.statements.iter_mut().enumerate() {
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } = statement {
                mark_reads(value, &keys, block_index, Some(index));
            }
        }
        if let Some(terminator) = &mut block.terminator {
            let mut ordinal = 0;
            terminator.reads_mut(|operand| mark_operand(operand, &keys, block_index, None, &mut ordinal));
        }
    }
}

/// Marks the index reads of one rvalue.
fn mark_reads(value: &mut Rvalue, keys: &HashSet<SiteKey>, block: usize, statement: Option<usize>) {
    let mut ordinal = 0;
    value.reads_mut(|operand| mark_operand(operand, keys, block, statement, &mut ordinal));
}

/// Marks one operand if its key is proven; advances the ordinal on every index read.
fn mark_operand(
    operand: &mut Operand,
    keys: &HashSet<SiteKey>,
    block: usize,
    statement: Option<usize>,
    ordinal: &mut usize,
) {
    if let Operand::Copy(Place::Index { bounds, .. }) | Operand::Move(Place::Index { bounds, .. }) =
        operand
    {
        let key = SiteKey {
            block,
            statement,
            ordinal: *ordinal,
        };
        *ordinal += 1;
        if keys.contains(&key) {
            *bounds = crate::IndexBounds::ProvenInBounds;
        }
    }
}

/// Reverse post-order of the blocks reachable from `entry`.
fn reverse_post_order(blocks: &[BasicBlock], entry: usize) -> Vec<usize> {
    let mut order = Vec::new();
    let mut visited = vec![false; blocks.len()];
    let mut stack = vec![(entry, false)];
    while let Some((block, expanded)) = stack.pop() {
        if expanded {
            order.push(block);
            continue;
        }
        if visited.get(block).copied().unwrap_or(true) {
            continue;
        }
        visited[block] = true;
        stack.push((block, true));
        if let Some(terminator) = &blocks[block].terminator {
            for successor in terminator.successors().into_iter().rev() {
                let successor = successor.0 as usize;
                if visited.get(successor) == Some(&false) {
                    stack.push((successor, false));
                }
            }
        }
    }
    order.reverse();
    order
}
