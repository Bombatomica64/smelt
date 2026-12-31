//! How often each site may run, for one run of the program: an estimate.
//!
//! A loop is taken to run [`TURNS`] times, and a function as often as the calls
//! of it do. Functions that call each other in a circle are taken to go round as
//! often as a loop. Only which answer is called the cheapest depends on this, not
//! whether it is right.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::search::Cost;
use super::translate::{Kind, Model};
use super::{Body, Name, Site, Step};
use crate::flow_graph::FlowGraph;
use smelt_hir::strong_components::strong_components;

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
    /// How much a copy there copies ([`super::size`]).
    pub size: &'a [u64],
    /// How far a copy there is from the first choice of several that run as often
    /// ([`rank`]).
    pub rank: &'a [u8],
}

impl Prices<'_> {
    /// What a copy at each site costs where the runs are to be the fewest. Between
    /// answers with as many runs, the one that copies less is the cheaper, and
    /// between two of those the one with copies of a lower rank.
    pub(super) fn runs_first(self) -> Vec<Cost> {
        // More than all ranks, and more than all that can be copied.
        let ranks = self.rank.iter().map(|rank| Cost::from(*rank));
        let part = ranks.clone().sum::<Cost>().saturating_add(1);
        let own = self.size.iter().zip(ranks).map(|(size, rank)| {
            let copied = Cost::from(*size).saturating_mul(part);
            copied.saturating_add(rank)
        });
        let run = own.clone().sum::<Cost>().saturating_add(1);
        let sites = self.runs.iter().zip(own);
        sites
            .map(|(runs, least)| Cost::from(*runs).saturating_mul(run).saturating_add(least))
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

/// The rank of a copy at each site, 0 for the first choice, for a program that copies
/// `today` where it does.
///
/// A copy changes its place only for a gain, so it is a second choice wherever there
/// is none today. Of two such places it is made where a value is kept: where a name
/// is given one that it could refer to, a copy is the third choice. An element that is read into a name is the exception: it is better copied
/// where it is kept, because the way there may not be taken, or the function it is
/// given to may only look at it. Where it is surely kept, the read copies it.
pub(super) fn rank(model: &Model, today: &[bool]) -> Vec<u8> {
    let mut rank: Vec<u8> = today.iter().map(|copies| u8::from(!copies)).collect();
    for (body, kinds) in model.program.iter().zip(&model.kind) {
        for step in body.blocks.iter().flat_map(|block| &block.steps) {
            if let Step::Site { site, to, .. } = step
                && let Some(kind) = kinds.get(*to)
                && matches!(model.settled.get(*kind), Some(None))
                && let Some(second @ 1) = rank.get_mut(*site)
            {
                *second = 2;
            }
        }
    }
    for (body, kinds) in model.program.iter().zip(&model.kind) {
        let mut elements = elements(body).peekable();
        if elements.peek().is_none() {
            continue;
        }
        let handed = handings(body);
        for (block, position, site, name) in elements {
            let kept = handed.get(&name).map_or(&[][..], Vec::as_slice);
            if is_surely_kept(model, (body, kinds), (block, position), kept) {
                continue;
            }
            let others = kept.iter().map(|(_, other, _)| (*other, 0));
            for (index, chosen) in others.chain([(site, 1)]) {
                if let Some(known) = rank.get_mut(index) {
                    *known = chosen;
                }
            }
        }
    }
    rank
}

/// The reads of an element in `body`: the block, the step in it, the site, and the
/// name that is filled.
fn elements(body: &Body) -> impl Iterator<Item = (usize, usize, Site, Name)> {
    body.blocks.iter().enumerate().flat_map(|(block, it)| {
        let steps = it.steps.iter().enumerate();
        steps.filter_map(move |(position, step)| match step {
            Step::Part { site, to, .. } => Some((block, position, *site, *to)),
            Step::Fresh { .. }
            | Step::Change(..)
            | Step::Store(..)
            | Step::Look(..)
            | Step::Site { .. }
            | Step::Ends(_)
            | Step::Call { .. } => None,
        })
    })
}

/// A block, and a step in it.
type StepAt = (usize, usize);

/// Where a value is handed on, at which site, and to which name.
type Handing = (StepAt, Site, Name);

/// Where `body` hands on what each name holds.
fn handings(body: &Body) -> HashMap<Name, Vec<Handing>> {
    let mut found: HashMap<Name, Vec<Handing>> = HashMap::new();
    for (block, it) in body.blocks.iter().enumerate() {
        for (position, step) in it.steps.iter().enumerate() {
            if let Some((site, to, from)) = step.hands() {
                let known = found.entry(from).or_default();
                known.push(((block, position), site, to));
            }
        }
    }
    found
}

/// Whether every way on from the step `at` of `body` hands its element to a place
/// that keeps it: one that comes before the program can go two ways. `handed` is
/// where it is handed on. A parameter that may be taken by reference is no such place.
fn is_surely_kept(
    model: &Model,
    (body, kinds): (&Body, &[Kind]),
    (mut block, position): StepAt,
    handed: &[Handing],
) -> bool {
    let may_refer = |to: Name| {
        kinds.get(to).is_some_and(|kind| {
            *kind < model.parameters && matches!(model.settled.get(*kind), Some(None))
        })
    };
    let keeps: Vec<StepAt> = handed
        .iter()
        .filter(|(_, site, to)| {
            !may_refer(*to) && model.sites.get(*site).is_some_and(|spot| !spot.asks)
        })
        .map(|(at, ..)| *at)
        .collect();
    if keeps.is_empty() {
        return false;
    }
    let mut from = position.saturating_add(1);
    let mut seen = HashSet::new();
    while seen.insert(block)
        && let Some(here) = body.blocks.get(block)
    {
        if keeps
            .iter()
            .any(|(row, step)| *row == block && *step >= from)
        {
            return true;
        }
        let [next] = *here.next.as_slice() else {
            return false;
        };
        (block, from) = (next, 0);
    }
    false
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
