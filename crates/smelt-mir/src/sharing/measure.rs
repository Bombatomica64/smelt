//! What the cheapest answer comes to for a program, in numbers.

use std::collections::{BTreeMap, HashSet};
use std::hash::BuildHasher;
use std::time::Instant;

use serde::Serialize;
use smelt_hir::Symbol;

use super::Step;
use super::decide::{Decision, Search, decide};
use super::runs::{estimate, sites_first};
use super::search::Method;
use super::signatures::Taken;
use super::table::{Handed, MOST, Position, Witness, model_of, rows};
use super::translate::{Model, Outside, Spot};
use crate::Mir;
use crate::format::{statement_text, terminator_text};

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
    /// The places that move now and copy under the answer.
    pub new_copies: Vec<NewCopy>,
    /// How long it took, in milliseconds.
    pub milliseconds: u128,
}

/// A place that moves now and copies under the answer.
#[derive(Clone, Debug, Serialize)]
pub struct NewCopy {
    /// The function.
    pub body: String,
    /// The place in it.
    pub place: Position,
    /// What the program does there.
    pub does: String,
    /// What is in the way of a move.
    pub witness: Witness,
    /// What the program does where that is.
    pub meets: String,
    /// How often this place runs.
    pub runs: u64,
    /// The places that copy a value for the same variable now and lend it under
    /// the answer.
    pub instead: Vec<Lender>,
}

/// A place that lends what it copies now: its body, and how often it runs.
pub type Lender = (String, Position, u64);

/// The choices of the two ends of a site: of who has the value, and who gets it.
type Ends = (usize, usize);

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
    for (least, weight) in [("sites", sites_first(&runs)), ("runs", runs.clone())] {
        tried.push(attempt(mir, &model, (least, &weight), &runs));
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
            let Step::Site { site, to, from } = step else {
                continue;
            };
            let taken = kinds.get(*to).and_then(|kind| model.settled.get(*kind));
            let is_lent = taken.is_some_and(|it| *it == Some(false));
            // What a settled signature only lends is copied to be kept, move or not.
            let from_lent = kinds.get(*from).and_then(|kind| model.settled.get(*kind));
            let is_forced = !is_lent && from_lent.is_some_and(|it| *it == Some(false));
            if is_forced || !is_lent && model.sites.get(*site).is_some_and(|spot| spot.copies) {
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
    mir: &Mir,
    model: &Model,
    (least, weight): (&'static str, &[u64]),
    runs: &[u64],
) -> Tried {
    let start = Instant::now();
    let decision = decide(
        model,
        Search {
            method: Method::BranchAndBound,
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
        new_copies: decision
            .iter()
            .flat_map(|it| new_copies(mir, model, it, runs))
            .collect(),
        milliseconds,
    }
}

/// The places that move now and copy under `decision`.
fn new_copies(mir: &Mir, model: &Model, decision: &Decision, runs: &[u64]) -> Vec<NewCopy> {
    let table = rows(model, decision);
    let bodies: Vec<_> = mir.bodies().collect();
    let text = |row: usize, at: Position| {
        let body = bodies.get(row)?;
        let block = body.blocks.iter().find(|block| block.id == at.block)?;
        Some(match at.statement {
            Some(index) => statement_text(block.statements.get(index)?),
            None => terminator_text(block.terminator.as_ref()?),
        })
    };
    let name = |row: usize| {
        mir.functions.get(row).map_or_else(
            || format!("closure {}", row.saturating_sub(mir.functions.len())),
            |function| {
                let known = mir.symbols.get(function.name);
                known.unwrap_or_default().to_owned()
            },
        )
    };
    let ends = ends(model);
    let instead = |site: usize| {
        let from = ends.get(&site).map(|(from, _)| *from);
        let fills = ends
            .iter()
            .filter(|(_, (_, to))| Some(*to) == from)
            .map(|(other, _)| *other);
        let lends = fills.filter_map(|other| {
            let spot = model.sites.get(other).filter(|spot| spot.copies)?;
            let is_kept = decision.answer.copies.get(other).copied()?;
            let times = runs.get(other).copied()?;
            (!is_kept).then(|| (name(row_of(model, spot)), spot.position(), times))
        });
        let mut all: Vec<_> = lends.collect();
        all.sort_by_key(|(body, _, times)| (body.clone(), *times));
        all
    };
    let moved = model.sites.iter().enumerate();
    moved
        .filter(|(_, spot)| !spot.copies)
        .filter_map(|(site, spot)| {
            let row = row_of(model, spot);
            let Handed::Copy(witness) = *table.get(row)?.handed.get(&spot.position())? else {
                return None;
            };
            Some(NewCopy {
                body: name(row),
                place: spot.position(),
                does: text(row, spot.position()).unwrap_or_default(),
                witness,
                meets: text(row, witness.at).unwrap_or_default(),
                runs: runs.get(site).copied().unwrap_or(1),
                instead: instead(site),
            })
        })
        .collect()
}

/// The choices of the two ends of each site: who has the value, and who gets it.
fn ends(model: &Model) -> BTreeMap<usize, Ends> {
    let mut ends = BTreeMap::new();
    for (body, kinds) in model.program.iter().zip(&model.kind) {
        for step in body.blocks.iter().flat_map(|block| &block.steps) {
            if let Step::Site { site, to, from } = step
                && let (Some(giver), Some(taker)) = (kinds.get(*from), kinds.get(*to))
            {
                ends.insert(*site, (*giver, *taker));
            }
        }
    }
    ends
}

/// How many locals are references under `decision`, parameters apart.
fn lent_locals(model: &Model, decision: &Decision) -> usize {
    let bodies = model.names.iter().zip(&model.kind).enumerate();
    bodies
        .flat_map(|(function, (names, kinds))| {
            let is_local = move |name: &usize| {
                let is_parameter = |kind: &usize| *kind < model.parameters;
                !kinds.get(*name).is_none_or(is_parameter) && !decision.answer.owns(function, *name)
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
