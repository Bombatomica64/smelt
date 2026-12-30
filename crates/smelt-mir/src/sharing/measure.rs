//! What the cheapest answer comes to for a program, in numbers.

use std::collections::{BTreeMap, HashSet};
use std::hash::BuildHasher;
use std::time::Instant;

use serde::Serialize;
use smelt_hir::Symbol;

use super::check::EXACT_FIELDS;
use super::decide::{Decision, Search, decide};
use super::facts::Facts;
use super::runs::{Prices, copied_today, estimate, rank};
use super::search::{Cost, Method};
use super::signatures::Taken;
use super::table::{Handed, MOST, Position, Program, References, Row, Witness, rows};
use super::translate::{Model, Outside, Spot};
use crate::format::{statement_text, terminator_text};
use crate::{LocalKind, Mir};

/// A group of choices whose cost has no certificate.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Uncertified {
    /// How many choices it has.
    pub choices: usize,
    /// What its answer costs.
    pub cost: u128,
    /// What no answer costs less than, by conflicts with none in common.
    pub bound: u128,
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
    /// How many partial answers were looked at, in all and at most for one group,
    /// over all rounds.
    pub looked: (usize, usize),
    /// How many groups took too long, and have the best answer that was found by
    /// then.
    pub cut: usize,
    /// The most partial answers held at once.
    pub held: usize,
    /// How often changed functions were looked at again.
    pub rounds: usize,
    /// What the program does with the values it hands on now, and what the answer
    /// does: how many places, by both.
    pub changes: BTreeMap<String, usize>,
    /// The places that copy under the answer.
    pub kept: Vec<Kept>,
    /// How long it took, in milliseconds.
    pub milliseconds: u128,
}

/// A place that copies under the answer.
#[derive(Clone, Debug, Serialize)]
pub struct Kept {
    /// The function.
    pub body: String,
    /// #992: its row.
    pub row: usize,
    /// #992: which end only some ways need.
    pub by_path: Option<&'static str>,
    /// The variable with the value, or with the field or the element that has it.
    pub variable: String,
    /// Whether the program moves the value now.
    pub moves_now: bool,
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
    /// Where it moves now: the places that copy a value for the same variable now
    /// and lend it under the answer.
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
    /// How many places copy only because the notes are exact up to a few fields into a
    /// value. A deeper note would show that nothing they need is touched there.
    pub copies_by_depth: usize,
    /// How long the answer takes that a build asks for ([`References::of`]), in
    /// milliseconds.
    pub build_milliseconds: u128,
}

/// Measures `mir`, whose `shared` classes have handles for instances. A `library`
/// is called from outside.
#[must_use]
pub fn measure(mir: &Mir, shared: &HashSet<Symbol, impl BuildHasher>, library: bool) -> Measured {
    let handles = &shared.iter().copied().collect();
    let Program {
        model,
        signatures,
        sizes,
        ..
    } = Program::of(mir, handles, library, &Facts::of(mir, handles));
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
    let today = copied_today(&model);
    let prices = Prices {
        runs: &runs,
        size: &sizes,
        rank: &rank(&model, &today),
    };
    for (least, weight) in [
        ("sites", prices.sites_first()),
        ("runs", prices.runs_first()),
    ] {
        tried.push(attempt(mir, &model, (least, &weight), &runs));
    }
    let copied = runs.iter().zip(&today).filter(|(_, is_copy)| **is_copy);
    let now = copied.fold((0_usize, 0_u64), |(sites, all), (times, _)| {
        (sites.saturating_add(1), all.saturating_add(*times))
    });
    let start = Instant::now();
    let _references = References::of(mir, handles, library, &Facts::of(mir, handles));
    Measured {
        build_milliseconds: start.elapsed().as_millis(),
        sites: model.sites.len(),
        copies_now: now,
        copies_by_depth: copies_by_depth(&model, &prices.sites_first()),
        outside,
        parameters,
        tried,
    }
}

/// Notes this deep stand for exact ones: a program would have to nest plain records
/// further, or go down one in a loop.
const DEEP: usize = 12;

/// How many places copy that would not if the notes were exact further in.
pub(super) fn copies_by_depth(model: &Model, weight: &[Cost]) -> usize {
    let copies = |exact| {
        let search = Search {
            method: Method::BranchAndBound,
            most: MOST,
            weight,
            certify: false,
            exact,
        };
        decide(model, search).map_or(model.sites.len(), |found| {
            found.answer.copies.iter().filter(|copies| **copies).count()
        })
    };
    copies(EXACT_FIELDS).saturating_sub(copies(DEEP))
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
    (least, weight): (&'static str, &[Cost]),
    runs: &[u64],
) -> Tried {
    let start = Instant::now();
    let decision = decide(
        model,
        Search {
            method: Method::BranchAndBound,
            most: MOST,
            weight,
            certify: true,
            exact: EXACT_FIELDS,
        },
    );
    let milliseconds = start.elapsed().as_millis();
    let table = decision
        .as_ref()
        .map_or_else(Vec::new, |it| rows(model, it));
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
        cut: groups.iter().filter(|group| group.found.is_cut).count(),
        held: groups
            .iter()
            .map(|group| group.found.held)
            .max()
            .unwrap_or(0),
        rounds: decision.as_ref().map_or(0, |it| it.rounds),
        changes: changes(model, &table)
            .into_iter()
            .fold(BTreeMap::new(), |mut counts, name| {
                count(&mut counts, &name);
                counts
            }),
        kept: decision
            .iter()
            .flat_map(|it| kept(mir, model, (it, &table), runs))
            .collect(),
        milliseconds,
    }
}

/// The places that copy under `decision`, whose rows are `table`.
fn kept(
    mir: &Mir,
    model: &Model,
    (decision, table): (&Decision, &[Row]),
    runs: &[u64],
) -> Vec<Kept> {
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
    let variable = |row: usize, spot: &Spot| {
        let local = spot.local?;
        let declared = bodies.get(row)?.locals.get(local.index())?;
        Some(match declared.kind {
            LocalKind::UserBinding(symbol)
            | LocalKind::Param {
                symbol: Some(symbol),
            } => mir.symbols.get(symbol)?.to_owned(),
            LocalKind::Param { symbol: None } | LocalKind::Temp => format!("_{}", local.index()),
        })
    };
    let numbered = model.sites.iter().enumerate();
    let sites = numbered.map(|(site, spot)| (Some(site), spot));
    let outside = model.outside.iter().map(|(spot, _)| (None, spot));
    sites
        .chain(outside)
        .filter_map(|(site, spot)| {
            let row = row_of(model, spot);
            let Handed::Copy(witness) = *table.get(row)?.handed.get(&spot.position())? else {
                return None;
            };
            let moves_now = !spot.copies;
            Some(Kept {
                row,
                by_path: super::by_path::Ways { model, answer: &decision.answer }.of(row, site, spot),
                body: name(row),
                variable: variable(row, spot).unwrap_or_default(),
                moves_now,
                place: spot.position(),
                does: text(row, spot.position()).unwrap_or_default(),
                witness,
                meets: text(row, witness.at).unwrap_or_default(),
                runs: site.and_then(|site| runs.get(site)).copied().unwrap_or(1),
                instead: site.filter(|_| moves_now).map_or_default(instead),
            })
        })
        .collect()
}

/// The choices of the two ends of each site: who has the value, and who gets it.
fn ends(model: &Model) -> BTreeMap<usize, Ends> {
    let mut ends = BTreeMap::new();
    for (body, kinds) in model.program.iter().zip(&model.kind) {
        for step in body.blocks.iter().flat_map(|block| &block.steps) {
            if let Some((site, to, from)) = step.hands()
                && let (Some(giver), Some(taker)) = (kinds.get(from), kinds.get(to))
            {
                ends.insert(site, (*giver, *taker));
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

/// What each place does with its value now and in `table`.
fn changes(model: &Model, table: &[Row]) -> Vec<String> {
    let mut now = BTreeMap::new();
    for spot in model
        .sites
        .iter()
        .chain(model.outside.iter().map(|(spot, _)| spot))
    {
        now.insert((row_of(model, spot), spot.position()), spot.copies);
    }
    let rows = table.iter().enumerate();
    rows.flat_map(|(index, row)| {
        let handed = row.handed.iter();
        handed.map(move |(position, how)| (index, position, how))
    })
    .map(|(row, position, how)| {
        let before = match now.get(&(row, *position)) {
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
