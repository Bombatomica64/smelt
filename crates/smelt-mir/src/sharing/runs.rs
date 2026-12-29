//! How often each site may run, for one run of the program: an estimate.
//!
//! A loop is taken to run [`TURNS`] times, and a function as often as the calls
//! of it do. Functions that call each other in a circle are taken to go round as
//! often as a loop. Only which answer is called the cheapest depends on this, not
//! whether it is right.

use std::collections::{BTreeMap, HashSet};

use super::search::Cost;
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

/// The numbers that tell two answers apart, one of each for every site.
#[derive(Clone, Copy, Debug)]
pub(super) struct Prices<'a> {
    /// How often the site runs.
    pub runs: &'a [u64],
    /// Whether a copy there is the second choice of two that run as often
    /// ([`second_choice`]).
    pub second: &'a [bool],
}

impl Prices<'_> {
    /// What a copy at each site costs where the runs are to be the fewest. One
    /// more run costs more than a copy at every site that is a second choice,
    /// which decides between answers with as many runs.
    pub(super) fn runs_first(self) -> Vec<Cost> {
        let run = self
            .runs
            .iter()
            .fold(1, |count: Cost, _| count.saturating_add(1));
        let sites = self.runs.iter().zip(self.second);
        sites
            .map(|(runs, is_second)| {
                let turns = Cost::from(*runs).saturating_mul(run);
                turns.saturating_add(Cost::from(*is_second))
            })
            .collect()
    }

    /// What a copy at each site costs where the fewest sites are to copy. One
    /// more site costs more than all of what [`Self::runs_first`] counts, which
    /// decides between answers with as many sites.
    pub(super) fn sites_first(self) -> Vec<Cost> {
        let within = self.runs_first();
        let site = within.iter().sum::<Cost>().saturating_add(1);
        within
            .iter()
            .map(|cost| site.saturating_add(*cost))
            .collect()
    }
}

/// Whether each site copies as the program is.
pub(super) fn copied_today(model: &Model) -> Vec<bool> {
    let mut today = vec![false; model.sites.len()];
    for (body, kinds) in model.program.iter().zip(&model.kind) {
        for step in body.blocks.iter().flat_map(|block| &block.steps) {
            let Some((site, to, from)) = step.hands() else {
                continue;
            };
            let is_lent = |name: usize| {
                let settled = kinds.get(name).and_then(|kind| model.settled.get(*kind));
                settled.is_some_and(|it| *it == Some(false))
            };
            let copies = model.sites.get(site).is_some_and(|spot| spot.copies);
            if let Some(known) = today.get_mut(site) {
                // What a settled signature only lends is copied to be kept, move or not.
                *known = !is_lent(to) && (copies || is_lent(from));
            }
        }
    }
    today
}

/// Where a copy is the second choice, for a program that copies `today` where it
/// does.
///
/// A copy changes its place only for a gain, so it is one wherever there is none
/// today. An element is the exception: it is better copied where it is kept than
/// where it is read, because the way that keeps it may not be taken, and the place
/// may turn out to only look at it.
pub(super) fn second_choice(model: &Model, today: &[bool]) -> Vec<bool> {
    let mut second: Vec<bool> = today.iter().map(|copies| !copies).collect();
    for body in &model.program {
        let steps = || body.blocks.iter().flat_map(|block| &block.steps);
        let elements: HashSet<usize> = steps()
            .filter(|step| matches!(step, Step::Part { .. }))
            .filter_map(Step::fills)
            .collect();
        for (site, _, from) in steps().filter_map(Step::hands) {
            if let Some(known) = second.get_mut(site)
                && elements.contains(&from)
            {
                *known = false;
            }
        }
        for step in steps() {
            if let Step::Part { site, .. } = step
                && let Some(known) = second.get_mut(*site)
            {
                *known = true;
            }
        }
    }
    second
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
                if let Some((site, ..)) = step.hands()
                    && let Some(known) = sites.get_mut(site)
                {
                    *known = runs.saturating_mul(function).min(MOST);
                }
            }
        }
    }
    sites
}
