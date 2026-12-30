//! The answer for a program, as data another pass can read.
//!
//! One [`Row`] for each body says which of its locals are references, and what
//! is done with every value it hands on: a borrow, a move, or a copy. A copy has
//! a [`Witness`]: what is in the way of doing without it, and where.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::BuildHasher;

use serde::Serialize;
use smelt_hir::Symbol;

#[cfg(test)]
use super::Step;
use super::check::{EXACT_FIELDS, leaving};
use super::clauses::{Choice, Judged, Points};
use super::decide::{Decision, Search, decide};
use super::facts::Facts;
use super::runs::{Prices, copied_today, estimate, second_choice};
use super::search::Method;
use super::signatures::{Exports, Signatures};
use super::size::sizes;
use super::translate::{Model, Outside, Source, Spot};
use super::views::{self, Views};
use super::{Answer, Body, Name, Site};
use crate::stored_fields::StoredFields;
use crate::written_parameters::Parameter;
use crate::{BlockId, BodyOwner, LocalId, Mir};

/// How many partial answers may be looked at in one group before it is cut.
pub(super) const MOST: usize = 200_000;

/// What the answer makes least.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Least {
    /// The places that copy, then how often they are estimated to run.
    Sites,
    /// How often they are estimated to run.
    Runs,
}

/// Where a body hands a value on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Position {
    /// The block.
    pub block: BlockId,
    /// The statement, or `None` for the terminator.
    pub statement: Option<usize>,
    /// Which of the operands it reads, from 1 in the order of evaluation. 0 where
    /// it stands for all of them.
    pub operand: usize,
}

/// What is in the way of handing a value on without a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Obstacle {
    /// The value is used again, and the place it goes to keeps it.
    UsedAgain,
    /// The variable only refers to the value: it belongs to a caller, or to
    /// another variable.
    Referred,
    /// The same, where a signature that the program does not decide says so.
    Signature,
    /// A field or an element keeps it.
    Container,
    /// A variable of the module keeps it.
    Global,
    /// A closure holds the variable too.
    Captured,
    /// The variable is a parameter taken by a reference that writes.
    Written,
    /// The variable may be read before it is assigned.
    Unbound,
}

/// What kind of reason an [`Obstacle`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Class {
    /// The program needs two holders.
    Needed,
    /// Code that is not in view may need them.
    Unknown,
    /// How the Rust is written asks for it.
    Rust,
}

impl Obstacle {
    /// The kind of reason it is.
    #[must_use]
    pub const fn class(self) -> Class {
        match self {
            Self::UsedAgain | Self::Referred => Class::Needed,
            Self::Signature => Class::Unknown,
            Self::Container | Self::Global | Self::Captured | Self::Written | Self::Unbound => {
                Class::Rust
            }
        }
    }
}

/// Why a copy stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Witness {
    /// What is in the way.
    pub obstacle: Obstacle,
    /// Where: the use that would find the value gone, or the copy itself.
    pub at: Position,
}

/// What is done with a value handed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handed {
    /// The place it goes to is a reference to it.
    Borrow,
    /// It leaves its variable.
    Move,
    /// It is copied.
    Copy(Witness),
}

/// What is decided for one body.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// The locals that are references to a value held elsewhere.
    pub lent: HashSet<LocalId>,
    /// The values it hands on.
    pub handed: BTreeMap<Position, Handed>,
}

/// What is decided for a program.
#[derive(Clone, Debug)]
pub struct Table {
    /// One row for each function, then one for each closure.
    rows: Vec<Row>,
    /// How many of them are functions'.
    functions: usize,
    /// How often the copies between names are estimated to run, for one run of the
    /// program.
    runs: u64,
}

/// What the generated code refers to where it is.
#[derive(Clone, Debug, Default)]
pub struct References {
    /// The parameters of functions that are taken by reference.
    pub lent: HashSet<Parameter>,
    /// The locals that refer to an element of a list.
    pub views: Views,
    /// The reads of a part of a variable that take it out ([`super::moves`]).
    pub(super) moved: Vec<(BodyOwner, Position)>,
}

impl References {
    /// The references of `mir`, whose classes `handles` have handles for instances.
    /// A `library` is called from outside.
    ///
    /// It is [`Table::of`] without what only a report reads: what is in the way of
    /// each copy, and what shows the answer to be the cheapest.
    ///
    /// `None` if no answer is right: then every parameter is taken by value, and
    /// every element is copied.
    #[must_use]
    pub fn of(mir: &Mir, handles: &HashSet<Symbol>, library: bool, facts: &Facts) -> Option<Self> {
        let mut program = Program::of(mir, handles, library, facts);
        let runs = estimate(&program.model);
        let (decision, views) = program.decided(mir, &runs, Least::Sites)?;
        let bodies = mir.functions.iter().zip(&program.model.names).enumerate();
        let mut lent = HashSet::new();
        for (row, (function, names)) in bodies {
            let params = function.params.iter().filter(|param| {
                let name = names.get(*param);
                name.is_some_and(|it| !decision.answer.owns(row, *it))
            });
            lent.extend(params.map(|param| (function.id, *param)));
        }
        Some(Self {
            lent,
            views,
            moved: parts_moved(&program.model, &decision.answer),
        })
    }
}

/// The reads that take a part out of its variable under `answer`.
fn parts_moved(model: &Model, answer: &Answer) -> Vec<(BodyOwner, Position)> {
    let sites = leaving(&model.program, answer, model.uses()).into_iter();
    let spots = sites.filter_map(|site| model.sites.get(site));
    spots.map(|spot| (spot.owner, spot.position())).collect()
}

/// A program as the model sees it, and what the model does not say of it.
pub(super) struct Program<'a> {
    /// The model.
    pub model: Model,
    /// How its parameters are taken.
    pub signatures: Signatures,
    /// What other analyses say of it.
    facts: &'a Facts,
    /// How much a copy at each site copies.
    pub sizes: Vec<u64>,
}

impl<'a> Program<'a> {
    /// The model of `mir`, whose classes `handles` have handles for instances. A
    /// `library` is called from outside.
    pub(super) fn of(
        mir: &Mir,
        handles: &HashSet<Symbol>,
        library: bool,
        facts: &'a Facts,
    ) -> Self {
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
            facts,
            stored: &StoredFields::of(&mir.classes, &mir.interfaces, &mir.accessor_fields),
        });
        Self {
            sizes: sizes(mir, handles, &model),
            model,
            signatures,
            facts,
        }
    }

    /// The cheapest answer in which every view gives its list back in time, with
    /// the views. A local whose view cannot is settled to own what it is given.
    fn decided(&mut self, mir: &Mir, runs: &[u64], least: Least) -> Option<(Decision, Views)> {
        let second = second_choice(&self.model, &copied_today(&self.model));
        let prices = Prices {
            runs,
            size: &self.sizes,
            second: &second,
        };
        let weight = match least {
            Least::Sites => prices.sites_first(),
            Least::Runs => prices.runs_first(),
        };
        let search = Search {
            method: Method::BranchAndBound,
            most: MOST,
            weight: &weight,
            certify: false,
            exact: EXACT_FIELDS,
        };
        loop {
            let decision = decide(&self.model, search)?;
            let decided = views::Decided {
                mir,
                model: &self.model,
                answer: &decision.answer,
                facts: self.facts,
            };
            match decided.views() {
                Ok(found) => return Some((decision, found)),
                // Each time some open choice is settled, so this ends.
                Err(refused) => {
                    for kind in refused {
                        *self.model.settled.get_mut(kind)? = Some(true);
                    }
                }
            }
        }
    }
}

impl Table {
    /// The table of `mir`, whose `shared` classes have handles for instances. A
    /// `library` is called from outside.
    ///
    /// `None` if no answer is right: then the program copies where it says so.
    #[must_use]
    pub fn of(
        mir: &Mir,
        shared: &HashSet<Symbol, impl BuildHasher>,
        library: bool,
        least: Least,
    ) -> Option<Self> {
        let handles = &shared.iter().copied().collect();
        let facts = Facts::of(mir, handles);
        let mut program = Program::of(mir, handles, library, &facts);
        let runs = estimate(&program.model);
        let (decision, _) = program.decided(mir, &runs, least)?;
        let copies = decision.answer.copies.iter().zip(&runs);
        Some(Self {
            rows: rows(&program.model, &decision),
            functions: mir.functions.len(),
            runs: copies
                .filter(|(is_copy, _)| **is_copy)
                .map(|(_, times)| *times)
                .sum(),
        })
    }

    /// How many places copy, by what is in the way.
    #[must_use]
    pub fn copies(&self) -> BTreeMap<Obstacle, usize> {
        let mut copies: BTreeMap<Obstacle, usize> = BTreeMap::new();
        for handed in self.rows.iter().flat_map(|row| row.handed.values()) {
            if let Handed::Copy(witness) = handed {
                let known = copies.entry(witness.obstacle).or_default();
                *known = known.saturating_add(1);
            }
        }
        copies
    }

    /// How often the copies between names are estimated to run, for one run of the
    /// program.
    #[must_use]
    pub const fn runs(&self) -> u64 {
        self.runs
    }

    /// What is decided for `owner`.
    #[must_use]
    pub fn row(&self, owner: BodyOwner) -> Option<&Row> {
        self.rows.get(match owner {
            BodyOwner::Function(id) => id.index(),
            BodyOwner::Closure(id) => self.functions.saturating_add(id.index()),
        })
    }
}

/// The rows of the bodies of `model`.
pub(super) fn rows(model: &Model, decision: &Decision) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::with_capacity(model.program.len());
    let owned = &decision.owned_kinds(model);
    for (function, names) in model.names.iter().enumerate() {
        let lent = names
            .iter()
            .filter(|(_, name)| !decision.answer.owns(function, **name))
            .map(|(local, _)| *local)
            .collect();
        let body = Decided {
            model,
            decision,
            owned,
            function,
        };
        rows.push(Row {
            lent,
            handed: body.handed(),
        });
    }
    let row_of: HashMap<BodyOwner, usize> = model.owners.iter().copied().zip(0..).collect();
    for (spot, outside) in &model.outside {
        let known = row_of.get(&spot.owner);
        let Some(row) = known.and_then(|index| rows.get_mut(*index)) else {
            continue;
        };
        let handed = if spot.copies {
            Handed::Copy(Witness {
                obstacle: outside.obstacle(),
                at: spot.position(),
            })
        } else {
            Handed::Move
        };
        row.handed.insert(spot.position(), handed);
    }
    rows
}

/// One body and what is decided for it.
#[derive(Clone, Copy)]
struct Decided<'a> {
    /// The program.
    model: &'a Model,
    /// What is decided for it.
    decision: &'a Decision,
    /// Whether the names of each kind own.
    owned: &'a [bool],
    /// The body.
    function: usize,
}

impl Decided<'_> {
    /// What is done with every value the body hands on.
    fn handed(self) -> BTreeMap<Position, Handed> {
        let answer = &self.decision.answer;
        let (Some(body), Some(uses)) = (
            self.model.program.get(self.function),
            self.model.uses().get(self.function),
        ) else {
            return BTreeMap::new();
        };
        let mut handed = BTreeMap::new();
        let Some(judged) = self.judged(&answer.copies) else {
            return handed;
        };
        let starts = OnceCell::new();
        let blocks = body.blocks.iter().enumerate();
        let steps = blocks.flat_map(|(home, block)| block.steps.iter().map(move |it| (home, it)));
        for (home, step) in steps {
            let Some((site, to, _)) = step.hands() else {
                continue;
            };
            let Some(spot) = self.model.sites.get(site) else {
                continue;
            };
            let how = if answer.copies(site) {
                let known = starts.get_or_init(|| judged.starts(body, uses));
                let found = self.witness((body, site), (home, known));
                Handed::Copy(found.unwrap_or_else(|| Witness {
                    obstacle: Obstacle::Referred,
                    at: spot.position(),
                }))
            } else if answer.owns(self.function, to) {
                Handed::Move
            } else {
                Handed::Borrow
            };
            handed.insert(spot.position(), how);
        }
        handed
    }

    /// The body under the answer, but for which sites copy.
    fn judged<'b>(self, copies: &'b [bool]) -> Option<Judged<'b>>
    where
        Self: 'b,
    {
        Some(Judged {
            kind: self.model.kind.get(self.function)?,
            owns: self.owned,
            copies,
            kinds: &self.model.kind,
            exact: EXACT_FIELDS,
        })
    }

    /// What goes wrong when `site` alone does without its copy. The answer has the
    /// fewest copies, so something does.
    ///
    /// `known` is where the references point at the start of each block under the
    /// answer, with the block of `site`.
    fn witness(self, (body, site): (&Body, Site), known: (usize, &[Points])) -> Option<Witness> {
        let uses = self.model.uses().get(self.function)?;
        let mut copies = self.decision.answer.copies.clone();
        *copies.get_mut(site)? = false;
        let judged = self.judged(&copies)?;
        let clash = judged.clashes_from(body, uses, known).into_iter().next()?;
        let is_settled = |(choice, _): &(Choice, bool)| match choice {
            Choice::Owns(kind) => {
                *kind < self.model.parameters
                    && self.model.settled.get(*kind).is_some_and(Option::is_some)
            }
            Choice::Copies(_) => false,
        };
        let by_signature = clash.clause.iter().any(is_settled);
        let copy = self.model.sites.get(site)?.position();
        let used = clash
            .reader
            .and_then(|reader| self.next_use(body, reader, clash.at));
        Some(Witness {
            obstacle: match clash.reader {
                _ if by_signature => Obstacle::Signature,
                Some(_) => Obstacle::UsedAgain,
                None => Obstacle::Referred,
            },
            at: used.unwrap_or(copy),
        })
    }

    /// The first place after `at` that uses `name`, along some path.
    fn next_use(self, body: &Body, name: Name, at: (usize, usize)) -> Option<Position> {
        let places = self.model.places.get(self.function)?;
        let mut work = VecDeque::from([(at.0, at.1.saturating_add(1))]);
        let mut seen = HashSet::new();
        while let Some((index, from)) = work.pop_front() {
            let Some(block) = body.blocks.get(index) else {
                continue;
            };
            let mut steps = block.steps.iter().enumerate().skip(from);
            let met = steps.find(|(_, step)| step.is_use_of(name) || step.fills() == Some(name));
            match met {
                Some((position, step)) if step.is_use_of(name) => {
                    return Some(places.get(index)?.get(position)?.position());
                }
                Some(_) => {}
                None => {
                    let after = block.next.iter().copied();
                    work.extend(after.filter(|it| seen.insert(*it)).map(|it| (it, 0)));
                }
            }
        }
        None
    }
}

impl Spot {
    /// Where it is in its body.
    pub(super) const fn position(&self) -> Position {
        Position {
            block: self.block,
            statement: self.statement,
            operand: self.operand,
        }
    }
}

impl Outside {
    /// What it is in the way of.
    const fn obstacle(self) -> Obstacle {
        match self {
            Self::Container => Obstacle::Container,
            Self::Global => Obstacle::Global,
            Self::Captured => Obstacle::Captured,
            Self::Written => Obstacle::Written,
            Self::Unbound => Obstacle::Unbound,
        }
    }
}

/// What is in the way of doing without the copy at `site`.
#[cfg(test)]
pub(super) fn witness_of(model: &Model, decision: &Decision, site: Site) -> Option<Witness> {
    let owned = &decision.owned_kinds(model);
    let mut bodies = model.program.iter().zip(model.uses()).enumerate();
    bodies.find_map(|(function, (body, uses))| {
        let has_site = |step: &Step| step.hands().is_some_and(|(other, ..)| other == site);
        let home = body.blocks.iter();
        let home = home
            .take_while(|block| !block.steps.iter().any(has_site))
            .count();
        body.blocks.get(home)?;
        let decided = Decided {
            model,
            decision,
            owned,
            function,
        };
        let starts = decided.judged(&decision.answer.copies)?.starts(body, uses);
        decided.witness((body, site), (home, &starts))
    })
}
