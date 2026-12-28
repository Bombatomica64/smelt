//! What each clash of an answer rules out.
//!
//! A clash needs a few choices to be as they are: that these names are
//! references, that this one owns, that these sites do not copy. The answer has to
//! change one of them, whatever else it says, and a [`Clause`] lists them. The
//! path a clash happens on does not depend on the answer, so a clause found under
//! one answer holds for all.
//!
//! [`super::check::settled`] is what decides that an answer is right. Nothing
//! relies on the clauses for that.

use std::collections::{BTreeMap, VecDeque};

use super::check::{Cell, later_uses};
use super::translate::Kind;
use super::{Body, Name, Site, Step};

/// One choice an answer makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Choice {
    /// Whether the names of this kind own their value.
    Owns(Kind),
    /// Whether this site copies.
    Copies(Site),
}

/// Choices of which one has to be as said here.
pub(crate) type Clause = Vec<(Choice, bool)>;

/// How a reference came to where it points: the choices that takes.
type Chain = Vec<(Choice, bool)>;

/// The references and the cells they may point to, each with one way it does.
type Points = BTreeMap<(Name, Cell), Chain>;

/// One function under an answer.
#[derive(Clone, Copy)]
pub(crate) struct Judged<'a> {
    /// The choice of each of its names.
    pub kind: &'a [Kind],
    /// Whether the names of a kind own.
    pub owns: &'a [bool],
    /// Whether a site copies.
    pub copies: &'a [bool],
    /// The choices of the names of every function.
    pub kinds: &'a [Vec<Kind>],
}

impl Judged<'_> {
    /// The choice of `name`.
    fn choice(self, name: Name) -> Kind {
        self.kind.get(name).copied().unwrap_or_default()
    }

    /// Whether `name` owns its value.
    fn has(self, name: Name) -> bool {
        self.owns.get(self.choice(name)).is_some_and(|owns| *owns)
    }

    /// Whether `site` copies.
    fn is_copy(self, site: Site) -> bool {
        self.copies.get(site).is_some_and(|copies| *copies)
    }

    /// That `name` owns, or does not.
    fn owning(self, name: Name, owns: bool) -> (Choice, bool) {
        (Choice::Owns(self.choice(name)), owns)
    }

    /// Where the references may point after `step`.
    fn advance(self, step: &Step, points: &mut Points) {
        let Some(filled) = step.fills().filter(|name| !self.has(*name)) else {
            return;
        };
        let is_reference = self.owning(filled, false);
        let ways: Vec<(Cell, Chain)> = match *step {
            Step::Fresh { place, .. } => vec![(Cell::Temporary(place), vec![is_reference])],
            Step::Site { site, .. } if self.is_copy(site) => vec![(
                Cell::Temporary(site),
                vec![is_reference, (Choice::Copies(site), true)],
            )],
            Step::Site { site, from, .. } => {
                let handed = [is_reference, (Choice::Copies(site), false)];
                self.ways(points, from)
                    .into_iter()
                    .map(|(cell, chain)| (cell, chain.into_iter().chain(handed).collect()))
                    .collect()
            }
            Step::Change(_) | Step::Look(_) | Step::Call { .. } => Vec::new(),
        };
        points.retain(|(name, _), _| *name != filled);
        points.extend(
            ways.into_iter()
                .map(|(cell, chain)| ((filled, cell), chain)),
        );
    }

    /// The cells `name` may read, each with what makes it.
    fn ways(self, points: &Points, name: Name) -> Vec<(Cell, Chain)> {
        if self.has(name) {
            return vec![(Cell::Variable(name), vec![self.owning(name, true)])];
        }
        points
            .range((name, Cell::Variable(0))..)
            .take_while(|((other, _), _)| *other == name)
            .map(|((_, cell), chain)| (*cell, chain.clone()))
            .collect()
    }

    /// Adds a clause for each of `readers` that reads `cell`, where `needs` is
    /// what else the clash takes.
    fn clash(
        self,
        points: &Points,
        cell: Cell,
        readers: impl Iterator<Item = Name>,
        needs: &[(Choice, bool)],
        clauses: &mut Vec<Clause>,
    ) {
        for reader in readers {
            for (read, chain) in self.ways(points, reader) {
                if read == cell {
                    clauses.push(refuted(needs.iter().copied().chain(chain)));
                }
            }
        }
    }

    /// The clauses of the clashes of `step`, where `later` are the names used
    /// after it.
    fn step(self, step: &Step, points: &Points, later: &[Name], clauses: &mut Vec<Clause>) {
        let others = |but: Name| later.iter().copied().filter(move |name| *name != but);
        match step {
            Step::Look(_) => {}
            Step::Fresh { place, name } => {
                let owns = self.has(*name);
                let cell = if owns {
                    Cell::Variable(*name)
                } else {
                    Cell::Temporary(*place)
                };
                let needs = [self.owning(*name, owns)];
                self.clash(points, cell, others(*name), &needs, clauses);
            }
            Step::Change(name) if self.has(*name) => {
                let needs = [self.owning(*name, true)];
                self.clash(
                    points,
                    Cell::Variable(*name),
                    others(*name),
                    &needs,
                    clauses,
                );
            }
            Step::Change(name) => clauses.push(vec![self.owning(*name, true)]),
            Step::Site { site, to, from } => {
                let copies = (Choice::Copies(*site), self.is_copy(*site));
                let needs = [self.owning(*to, self.has(*to)), copies];
                if self.has(*to) {
                    self.clash(
                        points,
                        Cell::Variable(*to),
                        others(*to),
                        &needs[..1],
                        clauses,
                    );
                    if copies.1 {
                        return;
                    }
                    if self.has(*from) {
                        let owned = [needs[0], needs[1], self.owning(*from, true)];
                        self.clash(points, Cell::Variable(*from), others(*to), &owned, clauses);
                    } else {
                        clauses.push(refuted(
                            needs.into_iter().chain([self.owning(*from, false)]),
                        ));
                    }
                } else if copies.1 {
                    self.clash(points, Cell::Temporary(*site), others(*to), &needs, clauses);
                }
            }
            Step::Call { function, args } => {
                self.given(*function, args, points, later, clauses);
            }
        }
    }

    /// The clauses of the arguments of a call that the callee takes for good.
    fn given(
        self,
        function: usize,
        args: &[Name],
        points: &Points,
        later: &[Name],
        clauses: &mut Vec<Clause>,
    ) {
        let taken = self.kinds.get(function).map_or(&[][..], Vec::as_slice);
        for ((index, given), kind) in args.iter().enumerate().zip(taken) {
            if !self.owns.get(*kind).is_some_and(|owns| *owns) {
                continue;
            }
            let needs = [
                (Choice::Owns(*kind), true),
                self.owning(*given, self.has(*given)),
            ];
            if !self.has(*given) {
                clauses.push(refuted(needs));
                continue;
            }
            let others = args.iter().enumerate();
            let others = others
                .filter(|(other, _)| *other != index)
                .map(|(_, name)| *name);
            let readers = later.iter().copied().chain(others);
            self.clash(points, Cell::Variable(*given), readers, &needs, clauses);
        }
    }

    /// The clauses of every clash of `body`.
    pub(crate) fn clauses(self, body: &Body) -> Vec<Clause> {
        let uses = later_uses(body);
        // As the check: a block that nothing leads to starts with no reference.
        let mut starts = vec![Points::new(); body.blocks.len()];
        let mut work: VecDeque<usize> = (0..body.blocks.len()).collect();
        while let Some(index) = work.pop_front() {
            let (Some(block), Some(start)) = (body.blocks.get(index), starts.get(index)) else {
                continue;
            };
            let mut points = start.clone();
            for step in &block.steps {
                self.advance(step, &mut points);
            }
            for next in &block.next {
                let Some(known) = starts.get_mut(*next) else {
                    continue;
                };
                let before = known.len();
                for (at, chain) in &points {
                    if !known.contains_key(at) {
                        known.insert(*at, chain.clone());
                    }
                }
                if before != known.len() && !work.contains(next) {
                    work.push_back(*next);
                }
            }
        }
        let mut clauses = Vec::new();
        for ((block, mut points), after) in body.blocks.iter().zip(starts).zip(&uses) {
            for (step, later) in block.steps.iter().zip(after) {
                self.step(step, &points, later, &mut clauses);
                self.advance(step, &mut points);
            }
        }
        clauses.sort();
        clauses.dedup();
        clauses
    }
}

/// That not all of `needs` hold.
fn refuted(needs: impl IntoIterator<Item = (Choice, bool)>) -> Clause {
    let mut clause: Clause = needs
        .into_iter()
        .map(|(choice, is)| (choice, !is))
        .collect();
    clause.sort_unstable();
    clause.dedup();
    clause
}
