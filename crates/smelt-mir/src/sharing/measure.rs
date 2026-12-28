//! What the cheapest answer comes to for a program, in numbers.

use std::collections::{BTreeMap, HashSet};
use std::hash::BuildHasher;
use std::time::Instant;

use serde::Serialize;
use smelt_hir::Symbol;

use super::Step;
use super::decide::{Decision, Search, decide};
use super::runs::estimate;
use super::search::Method;
use super::signatures::Taken;
use super::table::{Handed, MOST, model_of, rows};
use super::translate::{Model, Outside, Spot};
use crate::Mir;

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
    /// How many locals that are no parameter are references.
    pub lent_locals: usize,
    /// How many partial answers were looked at, in all and in one group.
    pub looked: (usize, usize),
    /// The most partial answers held at once.
    pub held: usize,
    /// How often changed functions were looked at again.
    pub rounds: usize,
    /// What the program does with the values it hands on now, and what the answer
    /// does: how many places, by both.
    pub changes: BTreeMap<String, usize>,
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
    let (model, signatures) = model_of(mir, shared, library);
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
        lent_locals: decision.iter().map(|it| lent_locals(model, it)).sum(),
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
        changes: decision.iter().flat_map(|it| changes(model, it)).fold(
            BTreeMap::new(),
            |mut counts, name| {
                count(&mut counts, &name);
                counts
            },
        ),
        milliseconds,
    }
}

/// How many locals are references under `decision`, parameters apart.
fn lent_locals(model: &Model, decision: &Decision) -> usize {
    let bodies = model.names.iter().zip(&model.kind).enumerate();
    bodies
        .flat_map(|(function, (names, kinds))| {
            let is_local = move |name: &usize| {
                let kind = kinds.get(*name).copied();
                kind.is_some_and(|kind| kind >= model.parameters)
                    && !decision.answer.owns(function, *name)
            };
            names.values().copied().filter(move |name| is_local(name))
        })
        .count()
}

/// What each place does with its value now and under `decision`.
fn changes(model: &Model, decision: &Decision) -> Vec<String> {
    let mut now = BTreeMap::new();
    for spot in model
        .sites
        .iter()
        .chain(model.outside.iter().map(|(spot, _)| spot))
    {
        now.insert((row_of(model, spot), spot.position()), spot.copies);
    }
    let rows = rows(model, decision).into_iter().enumerate();
    rows.flat_map(|(index, row)| {
        let handed = row.handed.into_iter();
        handed.map(move |(position, how)| (index, position, how))
    })
    .map(|(row, position, how)| {
        let before = match now.get(&(row, position)) {
            Some(true) => "copy",
            Some(false) | None => "move",
        };
        match how {
            Handed::Borrow => format!("{before} -> borrow"),
            Handed::Move => format!("{before} -> move"),
            Handed::Copy(witness) => {
                let obstacle = witness.obstacle;
                format!("{before} -> copy: {:?}, {obstacle:?}", obstacle.class())
            }
        }
    })
    .collect()
}

/// The row of the body `spot` is in.
fn row_of(model: &Model, spot: &Spot) -> usize {
    let mut owners = model.owners.iter();
    owners.position(|owner| *owner == spot.owner).unwrap_or(0)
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
