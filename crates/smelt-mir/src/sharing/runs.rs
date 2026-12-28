//! How often each site may run, for one run of the program: an estimate.
//!
//! A loop is taken to run [`TURNS`] times, and a function as often as the calls
//! of it do. Functions that call each other in a circle are taken to go round as
//! often as a loop. Only which answer is called the cheapest depends on this, not
//! whether it is right.

use std::collections::BTreeMap;

use super::translate::Model;
use super::{Body, Step};
use crate::flow_graph::FlowGraph;
use crate::strong_components::strong_components;

/// How often a loop is taken to run.
const TURNS: u64 = 10;

/// No estimate is above this, so that sums stay exact.
const MOST: u64 = 1_000_000_000;

/// A function that calls another, and how often in one run.
type Caller = (usize, u64);

/// How often each block of `body` runs for one run of it.
fn blocks(body: &Body) -> Vec<u64> {
    let next: Vec<Vec<usize>> = body.blocks.iter().map(|block| block.next.clone()).collect();
    let graph = FlowGraph::new(0, next);
    let (dominators, before) = (graph.dominators(), graph.predecessors());
    let mut runs = vec![1_u64; body.blocks.len()];
    // The blocks of the loops of each head.
    let mut loops: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (block, step) in body.blocks.iter().enumerate() {
        for head in &step.next {
            if dominators.dominates(*head, block) {
                loops.entry(*head).or_default().push(block);
            }
        }
    }
    for (head, mut work) in loops {
        let mut within = vec![false; body.blocks.len()];
        if let Some(known) = within.get_mut(head) {
            *known = true;
        }
        while let Some(block) = work.pop() {
            if let Some(known) = within.get_mut(block)
                && !std::mem::replace(known, true)
            {
                work.extend(before.get(block).into_iter().flatten());
            }
        }
        for (times, _) in runs.iter_mut().zip(within).filter(|(_, is_in)| *is_in) {
            *times = times.saturating_mul(TURNS).min(MOST);
        }
    }
    runs
}

/// What a copy at each site costs where the fewest sites are to copy: one more
/// site costs more than any number of runs, which decide between answers with as
/// many sites.
pub(super) fn sites_first(runs: &[u64]) -> Vec<u64> {
    let site = runs.iter().sum::<u64>().saturating_add(1);
    runs.iter().map(|run| site.saturating_add(*run)).collect()
}

/// How often each site runs, for one run of every function no other calls.
pub(super) fn estimate(model: &Model) -> Vec<u64> {
    let blocks: Vec<Vec<u64>> = model.program.iter().map(blocks).collect();
    // Who calls each function, and how often in one run.
    let mut calls: Vec<Vec<Caller>> = vec![Vec::new(); model.program.len()];
    for (caller, (body, times)) in model.program.iter().zip(&blocks).enumerate() {
        for (block, runs) in body.blocks.iter().zip(times) {
            for step in &block.steps {
                if let Step::Call { function, .. } = step
                    && let Some(known) = calls.get_mut(*function)
                {
                    known.push((caller, *runs));
                }
            }
        }
    }
    let callers = |function: usize| -> Vec<usize> {
        let known = calls.get(function).into_iter().flatten();
        known.map(|(caller, _)| *caller).collect()
    };
    let circle = strong_components(0..model.program.len(), callers);
    // A caller comes first.
    let mut order: Vec<usize> = (0..model.program.len()).collect();
    order.sort_by_key(|function| (circle.get(function).copied(), *function));
    let mut functions = vec![1_u64; model.program.len()];
    for members in order.chunk_by(|left, right| circle.get(left) == circle.get(right)) {
        let mut runs = 0_u64;
        let mut goes_round = false;
        for (caller, times) in members
            .iter()
            .filter_map(|member| calls.get(*member))
            .flatten()
        {
            if members.contains(caller) {
                goes_round = true;
            } else {
                let outer = functions.get(*caller).copied().unwrap_or(1);
                runs = runs.saturating_add(outer.saturating_mul(*times)).min(MOST);
            }
        }
        let turns = if goes_round { TURNS } else { 1 };
        for member in members {
            if let Some(known) = functions.get_mut(*member) {
                *known = runs.max(1).saturating_mul(turns).min(MOST);
            }
        }
    }
    let mut sites = vec![1; model.sites.len()];
    for ((body, times), function) in model.program.iter().zip(&blocks).zip(functions) {
        for (block, runs) in body.blocks.iter().zip(times) {
            for step in &block.steps {
                if let Step::Site { site, .. } = step
                    && let Some(known) = sites.get_mut(*site)
                {
                    *known = runs.saturating_mul(function).min(MOST);
                }
            }
        }
    }
    sites
}
