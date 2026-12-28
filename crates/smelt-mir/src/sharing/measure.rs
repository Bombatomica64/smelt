//! What the cheapest answer comes to for a program, in numbers.

use std::collections::{BTreeMap, HashSet};
use std::hash::BuildHasher;
use std::time::Instant;

use serde::Serialize;
use smelt_hir::Symbol;

use super::Step;
use super::decide::{Search, decide};
use super::runs::estimate;
use super::search::Method;
use super::signatures::{Exports, Signatures, Taken};
use super::translate::{Model, Outside, Source};
use crate::Mir;

/// How many partial answers may be looked at in one group.
const MOST: usize = 200_000;

/// A group of choices whose cost has no certificate.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Uncertified {
    /// How many choices it has.
    pub choices: usize,
    /// What its answer costs.
    pub cost: u64,
    /// What no answer costs less than, by conflicts with none in common.
    pub bound: u64,
}

/// The numbers of one way to look for the answer.
#[derive(Clone, Debug, Serialize)]
pub struct Tried {
    /// What was made least: `sites` or `runs`.
    pub least: &'static str,
    /// The method.
    pub method: &'static str,
    /// Whether there is an answer.
    pub found: bool,
    /// How many sites copy.
    pub copies: usize,
    /// How often they are estimated to run.
    pub runs: u64,
    /// How many groups of choices depend on each other.
    pub groups: usize,
    /// How many choices the largest has.
    pub largest: usize,
    /// How many groups need a copy.
    pub costly: usize,
    /// How many of those have as many conflicts with none in common.
    pub certified: usize,
    /// The groups that do not.
    pub uncertified: Vec<Uncertified>,
    /// How many parameters no signature settles, and how many of them own.
    pub parameters: (usize, usize),
    /// How many partial answers were looked at, in all and in one group.
    pub looked: (usize, usize),
    /// The most partial answers held at once.
    pub held: usize,
    /// How often changed functions were looked at again.
    pub rounds: usize,
    /// How long it took, in milliseconds.
    pub milliseconds: u128,
}

/// The numbers of a program.
#[derive(Clone, Debug, Serialize)]
pub struct Measured {
    /// Places that hand a local's value on.
    pub sites: usize,
    /// How many of them copy now, and how often those are estimated to run.
    /// Those that fill a parameter taken by reference do not.
    pub copies_now: (usize, u64),
    /// Values handed on that are copies whatever the answer, by reason.
    pub outside: BTreeMap<String, usize>,
    /// Parameters, by how they are taken.
    pub parameters: BTreeMap<String, usize>,
    /// Each way the answer was looked for.
    pub tried: Vec<Tried>,
}

/// Measures `mir`, whose `shared` classes have handles for instances. A `library`
/// is called from outside.
#[must_use]
pub fn measure(mir: &Mir, shared: &HashSet<Symbol, impl BuildHasher>, library: bool) -> Measured {
    let handles = &shared.iter().copied().collect();
    let exports = if library {
        Exports::Outside
    } else {
        Exports::Inside
    };
    let signatures = Signatures::of(mir, handles, exports);
    let model = Model::of(Source {
        mir,
        shared: handles,
        signatures: &signatures,
    });
    let mut outside: BTreeMap<String, usize> = BTreeMap::new();
    for (_, reason) in &model.outside {
        count(&mut outside, reason.text());
    }
    let mut parameters: BTreeMap<String, usize> = BTreeMap::new();
    for taken in (0..mir.functions.len()).flat_map(|row| signatures.parameters(row)) {
        count(&mut parameters, taken.text());
    }
    let runs = estimate(&model);
    let mut tried = Vec::new();
    for (least, weight) in [("sites", vec![1; runs.len()]), ("runs", runs.clone())] {
        for (name, method) in [
            ("branch and bound", Method::BranchAndBound),
            ("A*", Method::AStar),
        ] {
            tried.push(attempt(&model, (least, &weight), (name, method), &runs));
        }
    }
    let now = copies_now(&model, &runs);
    Measured {
        sites: model.sites.len(),
        copies_now: now,
        outside,
        parameters,
        tried,
    }
}

/// The sites that copy as the program is, and how often they run.
fn copies_now(model: &Model, runs: &[u64]) -> (usize, u64) {
    let mut now = (0_usize, 0_u64);
    for (body, kinds) in model.program.iter().zip(&model.kind) {
        for step in body.blocks.iter().flat_map(|block| &block.steps) {
            let Step::Site { site, to, .. } = step else {
                continue;
            };
            let settled = kinds.get(*to).and_then(|kind| model.settled.get(*kind));
            let is_lent = settled.is_some_and(|settled| *settled == Some(false));
            if !is_lent && model.sites.get(*site).is_some_and(|spot| spot.copies) {
                now.0 = now.0.saturating_add(1);
                now.1 = now.1.saturating_add(runs.get(*site).copied().unwrap_or(1));
            }
        }
    }
    now
}

/// Counts one more `name`.
fn count(counts: &mut BTreeMap<String, usize>, name: &str) {
    let known = counts.entry(name.to_owned()).or_default();
    *known = known.saturating_add(1);
}

/// Looks for the answer in one way.
fn attempt(
    model: &Model,
    (least, weight): (&'static str, &[u64]),
    (name, method): (&'static str, Method),
    runs: &[u64],
) -> Tried {
    let start = Instant::now();
    let decision = decide(
        model,
        Search {
            method,
            most: MOST,
            weight,
        },
    );
    let milliseconds = start.elapsed().as_millis();
    let groups = decision.as_ref().map_or(&[][..], |it| &it.groups);
    let costly = groups.iter().filter(|group| group.found.cost > 0);
    let (certified, open): (Vec<_>, Vec<_>) =
        costly.partition(|group| group.found.bound == group.found.cost);
    let copying: Vec<u64> = decision
        .iter()
        .flat_map(|it| it.answer.copies.iter().zip(runs))
        .filter(|(copies, _)| **copies)
        .map(|(_, times)| *times)
        .collect();
    let owned: HashSet<usize> = decision.iter().flat_map(|it| it.owned(model)).collect();
    let parameters = model.settled.iter().take(model.parameters).zip(0..);
    let free: Vec<usize> = parameters
        .filter(|(settled, _)| settled.is_none())
        .map(|(_, kind)| kind)
        .collect();
    Tried {
        least,
        method: name,
        found: decision.is_some(),
        copies: copying.len(),
        runs: copying.iter().sum(),
        groups: groups.len(),
        largest: groups
            .iter()
            .map(|group| group.choices.len())
            .max()
            .unwrap_or(0),
        costly: certified.len().saturating_add(open.len()),
        certified: certified.len(),
        uncertified: open
            .iter()
            .map(|group| Uncertified {
                choices: group.choices.len(),
                cost: group.found.cost,
                bound: group.found.bound,
            })
            .collect(),
        parameters: (
            free.len(),
            free.iter().filter(|kind| owned.contains(kind)).count(),
        ),
        looked: (
            groups.iter().map(|group| group.found.looked).sum(),
            groups
                .iter()
                .map(|group| group.found.looked)
                .max()
                .unwrap_or(0),
        ),
        held: groups
            .iter()
            .map(|group| group.found.held)
            .max()
            .unwrap_or(0),
        rounds: decision.as_ref().map_or(0, |it| it.rounds),
        milliseconds,
    }
}

impl Outside {
    /// Its name in a report.
    const fn text(self) -> &'static str {
        match self {
            Self::Container => "read out of a field or an element",
            Self::Global => "read out of a module variable",
            Self::Captured => "a closure holds the variable too",
            Self::Written => "a parameter the function writes into",
            Self::Unbound => "a variable that may have no value yet",
        }
    }
}

impl Taken {
    /// Its name in a report.
    const fn text(self) -> &'static str {
        match self {
            Self::Free => "decided",
            Self::Owned => "settled: owned",
            Self::Lent => "settled: a receiver",
            Self::Written => "settled: written into",
        }
    }
}
