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

use std::collections::{BTreeMap, HashSet, VecDeque};

use super::check::{Before, Cell, Mark, Uses, onward, walk_back};
use super::region::{Later, Region};
use super::translate::Kind;
use super::{Block, Body, Name, Path, Site, Step, WHOLE};

/// One choice an answer makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Choice {
    /// Whether the names of this kind own their value.
    Owns(Kind),
    /// Whether this site copies.
    Copies(Site),
}

/// Choices of which one has to be as said here.
pub(super) type Clause = Vec<(Choice, bool)>;

/// A clash of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Clash {
    /// What it rules out.
    pub clause: Clause,
    /// The block and the step it happens at.
    pub at: (usize, usize),
    /// The name used later that would read a value no longer there. `None` where
    /// the step takes, or writes into, a value that its name only refers to.
    pub reader: Option<Name>,
}

/// How a reference came to where it points: the choices that takes.
type Chain = Vec<(Choice, bool)>;

/// A clause, and the reader of its clash.
type Found = (Clause, Option<Name>);

/// The references and where they may point, each with one way it does.
pub(super) type Points = BTreeMap<Name, BTreeMap<Cell, Chain>>;

/// What is known where a step is taken.
#[derive(Clone, Copy)]
struct Moment<'a> {
    /// Where the references may point.
    points: &'a Points,
    /// What is used after it.
    later: &'a Later,
}

impl<'a> Moment<'a> {
    /// What is used after it of the names other than `but`.
    fn others(self, but: Name) -> impl Iterator<Item = (Name, &'a Region)> {
        self.later.iter().filter(move |(name, _)| *name != but)
    }
}

/// One function under an answer.
#[derive(Clone, Copy)]
pub(super) struct Judged<'a> {
    /// The choice of each of its names.
    pub kind: &'a [Kind],
    /// Whether the names of a kind own.
    pub owns: &'a [bool],
    /// Whether a site copies.
    pub copies: &'a [bool],
    /// The choices of the names of every function.
    pub kinds: &'a [Vec<Kind>],
    /// How many fields into a cell it is said exactly where a reference points.
    pub exact: usize,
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

    /// Where the references may point after `step`. The reference that it fills, with
    /// where that pointed before.
    fn advance(self, step: &Step, points: &mut Points) -> Before<BTreeMap<Cell, Chain>> {
        let filled = step.fills().filter(|name| !self.has(*name))?;
        let is_reference = self.owning(filled, false);
        let ways: BTreeMap<Cell, Chain> = match step {
            Step::Fresh { place, .. } => {
                BTreeMap::from([(Cell::Temporary(*place), vec![is_reference])])
            }
            Step::Site { site, .. } | Step::Part { site, .. } if self.is_copy(*site) => {
                let copied = vec![is_reference, (Choice::Copies(*site), true)];
                BTreeMap::from([(Cell::Temporary(*site), copied)])
            }
            Step::Site {
                site, from, path, ..
            } => {
                let handed = [is_reference, (Choice::Copies(*site), false)];
                self.ways(points, *from)
                    .into_iter()
                    .map(|(target, chain)| {
                        (
                            target.part(path, self.exact),
                            chain.into_iter().chain(handed).collect(),
                        )
                    })
                    .collect()
            }
            Step::Part {
                site, from, path, ..
            } => {
                let taken = [is_reference, (Choice::Copies(*site), false)];
                let lent = (!self.has(*from))
                    .then(|| (Cell::Lent, vec![self.owning(*from, false)]))
                    .into_iter();
                lent.chain(self.ways(points, *from))
                    .filter_map(|(target, chain)| {
                        let part = target.behind((path, self.exact), filled, *site)?;
                        Some((part, chain.into_iter().chain(taken).collect()))
                    })
                    .collect()
            }
            Step::Change(..)
            | Step::Store(..)
            | Step::Look(..)
            | Step::Ends(_)
            | Step::Call { .. } => BTreeMap::new(),
        };
        Some((filled, points.insert(filled, ways)))
    }

    /// What `name` may read, each with what makes it.
    fn ways(self, points: &Points, name: Name) -> Vec<(Cell, Chain)> {
        if self.has(name) {
            return vec![(Cell::Variable(name), vec![self.owning(name, true)])];
        }
        points
            .get(&name)
            .into_iter()
            .flatten()
            .map(|(target, chain)| (target.clone(), chain.clone()))
            .collect()
    }

    /// A clause for each of `readers` that needs what is written at `mark`, where
    /// `needs` is what else the clash takes.
    fn clash<'r>(
        self,
        points: &Points,
        mark: Mark<'_>,
        readers: impl Iterator<Item = (Name, &'r Region)>,
        needs: &[(Choice, bool)],
    ) -> Vec<Found> {
        let cell = mark.cell();
        self.refused(points, readers, needs, |(name, region), read| {
            if self.has(name) {
                mark.is_in(name, region)
            } else {
                read.meets(&cell)
            }
        })
    }

    /// A clause for each of `readers` that reads a cell that `is_gone`.
    fn refused<'r>(
        self,
        points: &Points,
        readers: impl Iterator<Item = (Name, &'r Region)>,
        needs: &[(Choice, bool)],
        is_gone: impl Fn((Name, &Region), &Cell) -> bool,
    ) -> Vec<Found> {
        readers
            .flat_map(|reader| {
                let ways = self.ways(points, reader.0).into_iter();
                ways.map(move |way| (reader, way))
            })
            .filter(|(reader, (read, _))| is_gone(*reader, read))
            .map(|(reader, (_, chain))| {
                let clause = refuted(needs.iter().copied().chain(chain));
                (clause, Some(reader.0))
            })
            .collect()
    }

    /// The clauses of the clashes of `step`, taken `at` a moment.
    fn step(self, step: &Step, at: Moment<'_>) -> Vec<Found> {
        match step {
            Step::Look(..) => Vec::new(),
            Step::Ends(sites) => {
                let readers = at.later.iter();
                self.refused(at.points, readers, &[], |_, read| read.is_through(sites))
            }
            Step::Fresh { place, name } => {
                let mut clauses = self.replaced(*name, at);
                if !self.has(*name) {
                    let needs = [self.owning(*name, false)];
                    let mark = Mark::Temporary(*place);
                    clauses.extend(self.clash(at.points, mark, at.others(*name), &needs));
                }
                clauses
            }
            Step::Part {
                site,
                to,
                from,
                path,
            } => {
                let mut clauses = self.replaced(*to, at);
                clauses.extend(self.taken((*site, *to), (*from, path), at));
                clauses
            }
            Step::Change(name, path) | Step::Store(name, path) if self.has(*name) => {
                let needs = [self.owning(*name, true)];
                let mark = Mark::Variable(*name, path);
                self.clash(at.points, mark, at.others(*name), &needs)
            }
            Step::Change(name, _) | Step::Store(name, _) => {
                vec![(vec![self.owning(*name, true)], None)]
            }
            Step::Site {
                site,
                to,
                from,
                path,
            } => {
                let mut clauses = self.replaced(*to, at);
                clauses.extend(self.handed((*site, *to), (*from, path), at));
                clauses
            }
            Step::Call { function, args } => self.given(*function, args, at),
        }
    }

    /// The clauses of a store into the variable of `name`: its value, or its
    /// guard.
    fn replaced(self, name: Name, at: Moment<'_>) -> Vec<Found> {
        self.clash(at.points, Mark::Variable(name, WHOLE), at.others(name), &[])
    }

    /// The clauses of the part of `from` at `path` that `to` is given at `site`.
    fn handed(
        self,
        (site, to): (Site, Name),
        (from, path): (Name, &Path),
        at: Moment<'_>,
    ) -> Vec<Found> {
        let filled = self.owning(to, self.has(to));
        let copies = (Choice::Copies(site), self.is_copy(site));
        match (filled.1, copies.1) {
            (true, true) | (false, false) => Vec::new(),
            (false, true) => {
                let mark = Mark::Temporary(site);
                self.clash(at.points, mark, at.others(to), &[filled, copies])
            }
            (true, false) => {
                let needs = [filled, copies, self.owning(from, self.has(from))];
                if self.has(from) {
                    let mark = Mark::Variable(from, path);
                    self.clash(at.points, mark, at.others(to), &needs)
                } else {
                    vec![(refuted(needs), None)]
                }
            }
        }
    }

    /// The clauses of what `to` takes at `site`, from behind the handle that is the
    /// part of `from` at `path`.
    fn taken(
        self,
        (site, to): (Site, Name),
        (from, path): (Name, &Path),
        at: Moment<'_>,
    ) -> Vec<Found> {
        let filled = self.owning(to, self.has(to));
        let copies = (Choice::Copies(site), self.is_copy(site));
        match (filled.1, copies.1) {
            (true, true) => Vec::new(),
            (false, true) => {
                let mark = Mark::Temporary(site);
                self.clash(at.points, mark, at.others(to), &[filled, copies])
            }
            (true, false) => vec![(refuted([filled, copies]), None)],
            // Reached through the guard that it would replace.
            (false, false) => {
                let handle = Region::at(path.clone());
                let guard = Mark::Variable(to, WHOLE);
                self.clash(
                    at.points,
                    guard,
                    std::iter::once((from, &handle)),
                    &[copies],
                )
            }
        }
    }

    /// The clauses of the arguments of a call that the callee takes for good.
    fn given(self, function: usize, args: &[Name], at: Moment<'_>) -> Vec<Found> {
        let taken = self.kinds.get(function).map_or(&[][..], Vec::as_slice);
        let mut clauses = Vec::new();
        for ((index, given), kind) in args.iter().enumerate().zip(taken) {
            if !self.owns.get(*kind).is_some_and(|owns| *owns) {
                continue;
            }
            let needs = [
                (Choice::Owns(*kind), true),
                self.owning(*given, self.has(*given)),
            ];
            if !self.has(*given) {
                clauses.push((refuted(needs), None));
                continue;
            }
            let whole = Region::whole();
            let others = (0..)
                .zip(args)
                .filter(|(other, _)| *other != index)
                .map(|(_, name)| (*name, &whole));
            let readers = at.later.iter().chain(others);
            let mark = Mark::Variable(*given, WHOLE);
            clauses.extend(self.clash(at.points, mark, readers, &needs));
        }
        clauses
    }

    /// The clauses of every clash of `body`.
    pub(super) fn clauses(self, body: &Body, uses: &Uses) -> Vec<Clause> {
        let clashes = self.clashes(body, uses).into_iter();
        let mut clauses: Vec<Clause> = clashes.map(|clash| clash.clause).collect();
        clauses.sort();
        clauses.dedup();
        clauses
    }

    /// Every clash of `body`, where `uses` is what it uses, in the order of its steps.
    pub(super) fn clashes(self, body: &Body, uses: &Uses) -> Vec<Clash> {
        let starts = self.starts(body, uses);
        let blocks = body.blocks.iter().zip(starts).enumerate();
        blocks
            .flat_map(|(index, (block, points))| self.clashes_in((index, block), uses, points))
            .collect()
    }

    /// Where the references may point at the start of each block of `body`.
    pub(super) fn starts(self, body: &Body, uses: &Uses) -> Vec<Points> {
        // As the check: a block that nothing leads to starts with no reference.
        let mut starts = vec![Points::new(); body.blocks.len()];
        let all = (0..body.blocks.len()).collect();
        for (index, points) in self.reached(body, uses, &starts, all) {
            if let Some(start) = starts.get_mut(index) {
                *start = points;
            }
        }
        starts
    }

    /// Every clash of `body` under an answer that differs from one without a clash in
    /// a single site, in the block at `home`. `starts` is where the references point
    /// under that one: what the site changes shows in the blocks it reaches, and in no
    /// other.
    pub(super) fn clashes_from(
        self,
        body: &Body,
        uses: &Uses,
        (home, starts): (usize, &[Points]),
    ) -> Vec<Clash> {
        let mut reached = self.reached(body, uses, starts, VecDeque::from([home]));
        if let Some(start) = starts.get(home) {
            reached.entry(home).or_insert_with(|| start.clone());
        }
        let blocks = reached.into_iter();
        blocks
            .filter_map(|(index, points)| Some(((index, body.blocks.get(index)?), points)))
            .flat_map(|(at, points)| self.clashes_in(at, uses, points))
            .collect()
    }

    /// Follows the references from the start of the blocks in `work`, where `known` is
    /// where they may point so far. The blocks for which that is not all, with all of
    /// it.
    fn reached(
        self,
        body: &Body,
        uses: &Uses,
        known: &[Points],
        mut work: VecDeque<usize>,
    ) -> BTreeMap<usize, Points> {
        let mut found: BTreeMap<usize, Points> = BTreeMap::new();
        let mut waiting: HashSet<usize> = work.iter().copied().collect();
        while let Some(index) = work.pop_front() {
            waiting.remove(&index);
            let reached = found.get(&index).or_else(|| known.get(index));
            let (Some(block), Some(start)) = (body.blocks.get(index), reached) else {
                continue;
            };
            let mut points = start.clone();
            for step in &block.steps {
                self.advance(step, &mut points);
            }
            for next in &block.next {
                let (Some(before), Some(used)) = (known.get(*next), uses.get(*next)) else {
                    continue;
                };
                // Nothing asks where a name points that is not used any more.
                let handed = used
                    .names()
                    .filter_map(|name| Some((name, points.get(&name)?)));
                let noted = found.get(next).unwrap_or(before);
                let mut added = Vec::new();
                for (name, ways) in handed {
                    let of_name = noted.get(&name);
                    let is_new = |target| !of_name.is_some_and(|it| it.contains_key(target));
                    let new = ways.iter().filter(|(target, _)| is_new(*target));
                    added.extend(new.map(|(target, chain)| (name, target.clone(), chain.clone())));
                }
                if added.is_empty() {
                    continue;
                }
                let start = found.entry(*next).or_insert_with(|| before.clone());
                for (name, target, chain) in added {
                    start.entry(name).or_default().insert(target, chain);
                }
                if waiting.insert(*next) {
                    work.push_back(*next);
                }
            }
        }
        found
    }

    /// The clashes of the block at `index`, at whose start the references may point to
    /// `points`.
    fn clashes_in(
        self,
        (index, block): (usize, &Block),
        uses: &Uses,
        mut points: Points,
    ) -> Vec<Clash> {
        let steps = block.steps.iter();
        let before = steps.map(|step| self.advance(step, &mut points)).collect();
        let mut found = Vec::with_capacity(block.steps.len());
        let mut later = onward(block, uses);
        walk_back(
            block,
            (before, &mut points),
            &mut later,
            |step, known, after| {
                found.push(self.step(
                    step,
                    Moment {
                        points: known,
                        later: after,
                    },
                ));
                true
            },
        );
        let in_order = found.into_iter().rev().enumerate();
        in_order
            .flat_map(|(position, here)| {
                here.into_iter().map(move |(clause, reader)| Clash {
                    clause,
                    at: (index, position),
                    reader,
                })
            })
            .collect()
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
