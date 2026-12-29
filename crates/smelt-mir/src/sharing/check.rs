//! The check of an [`Answer`]: `Settled.settled` of the proofs.
//!
//! [`Notes`] say, for the start of every block, what is used of each name from
//! there on and where each of them that is a reference may point. [`Notes::of`] finds
//! them; nothing relies on how. [`settled`] walks each block once from its notes,
//! asks that they give the notes of the blocks after it, and that no step has a
//! clash.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::region::{Later, Region};
use super::{Answer, Block, Body, Function, Name, Path, Site, Step, WHOLE};

#[cfg(test)]
mod notes_tests;

/// How many fields into a cell a note says exactly where a reference points.
/// Further in it stands for everything there. A loop that goes one field further
/// each time round then has notes with an end. What that costs is counted
/// ([`super::measure`]).
pub(super) const EXACT_FIELDS: usize = 3;

/// Where a value is held, of what a function can write itself. A value that a
/// caller lent is held in none of these, unless a part of it is read.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Cell {
    /// The variable of a name that owns.
    Variable(Name),
    /// The temporary of a place that fills a reference.
    Temporary(usize),
    /// Somewhere with the caller. Which of its cells makes no difference.
    Lent,
    /// A field of what is in another cell.
    Inside {
        /// The number of the field.
        field: usize,
        /// The cell around it.
        around: Rc<Self>,
    },
    /// What a guard took from behind the handle in another cell.
    Kept {
        /// The guard.
        guard: Name,
        /// The site.
        site: Site,
        /// The cell of the handle.
        within: Rc<Self>,
    },
}

impl Cell {
    /// The part at `path` of what is here.
    fn at(self, path: &Path) -> Self {
        path.iter().fold(self, |around, field| Self::Inside {
            field: *field,
            around: Rc::new(around),
        })
    }

    /// Whether `other` is this cell, or a part of what is in it.
    fn covers(&self, other: &Self) -> bool {
        self == other || matches!(other, Self::Inside { around, .. } if self.covers(around))
    }

    /// Whether what is read in this cell needs `other` to stay as it is. It is a
    /// part of whatever is around it. What is behind a handle needs its guard, and
    /// the handle with all that is in it.
    fn rests(&self, other: &Self) -> bool {
        self == other
            || match self {
                Self::Inside { around, .. } => around.rests(other),
                Self::Kept { guard, within, .. } => {
                    *other == Self::Variable(*guard) || within.meets(other)
                }
                Self::Variable(_) | Self::Temporary(_) | Self::Lent => false,
            }
    }

    /// Whether what a reference to this cell can read needs `other`.
    pub(super) fn meets(&self, other: &Self) -> bool {
        self.rests(other) || self.covers(other)
    }

    /// How many fields into the variable, the temporary or the guard's value it is.
    fn depth(&self) -> usize {
        match self {
            Self::Inside { around, .. } => around.depth().saturating_add(1),
            Self::Variable(_) | Self::Temporary(_) | Self::Lent | Self::Kept { .. } => 0,
        }
    }

    /// Whether it is a part that one of `sites` took, or is reached through one.
    pub(super) fn is_through(&self, sites: &[Site]) -> bool {
        match self {
            Self::Kept { site, within, .. } => sites.contains(site) || within.is_through(sites),
            Self::Inside { around, .. } => around.is_through(sites),
            Self::Variable(_) | Self::Temporary(_) | Self::Lent => false,
        }
    }
}

/// Where a reference may point.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Target {
    /// The cell.
    pub cell: Cell,
    /// Whether it may be anywhere in what the cell holds.
    is_further_in: bool,
}

impl From<Cell> for Target {
    fn from(cell: Cell) -> Self {
        // Which of the caller's cells it is makes no difference.
        let is_further_in = cell == Cell::Lent;
        Self {
            cell,
            is_further_in,
        }
    }
}

impl Target {
    /// The part at `path` of what is here, said exactly up to `exact` fields.
    pub(super) fn at(self, path: &Path, exact: usize) -> Self {
        if self.is_further_in {
            return self;
        }
        let left = exact.saturating_sub(self.cell.depth());
        Self {
            cell: self.cell.at(&path.iter().take(left).copied().collect()),
            is_further_in: path.len() > left,
        }
    }

    /// What `guard` takes at `site` from behind the handle that is the part of
    /// what is here at `path`. `None` where it is reached through `guard` itself:
    /// that is a clash, and without an end in a loop.
    pub(super) fn behind(
        self,
        (path, exact): (&Path, usize),
        guard: Name,
        site: Site,
    ) -> Option<Self> {
        (!self.cell.meets(&Cell::Variable(guard))).then(|| {
            let within = Rc::new(self.at(path, exact).cell);
            Self::from(Cell::Kept {
                guard,
                site,
                within,
            })
        })
    }
}

/// What a step writes: a part of a variable, or the temporary of a place.
#[derive(Clone, Copy, Debug)]
pub(super) enum Mark<'a> {
    /// What the name holds, at the path and further in.
    Variable(Name, &'a Path),
    /// The temporary.
    Temporary(usize),
}

impl Mark<'_> {
    /// Its cell.
    pub(super) fn cell(self) -> Cell {
        match self {
            Self::Variable(name, path) => Cell::Variable(name).at(path),
            Self::Temporary(place) => Cell::Temporary(place),
        }
    }

    /// Whether `region` of `name`, which owns its value, holds some of it there.
    pub(super) fn is_in(self, name: Name, region: &Region) -> bool {
        match self {
            Self::Variable(written, path) => written == name && region.hits(path),
            Self::Temporary(_) => false,
        }
    }
}

/// The references, each with where it may point.
type Reach = BTreeMap<Name, BTreeSet<Target>>;

/// What is known at the start of each block of a function.
#[derive(Clone, Debug, Default)]
pub(super) struct Notes {
    /// What some path uses.
    live: Vec<Later>,
    /// Where the references may point that some path uses. Without the others
    /// they stay small in a long function.
    reach: Vec<Reach>,
}

/// What is used later, name by name.
pub(super) type Used = Vec<(Name, Region)>;

/// What some path uses. No answer changes it.
#[derive(Clone, Debug, Default)]
pub(super) struct Uses {
    /// From the start of each block on.
    pub starts: Vec<Later>,
    /// After each step, by block.
    pub later: Vec<Vec<Used>>,
}

/// What is known right after a step.
#[derive(Clone, Copy)]
struct Moment<'a> {
    /// Where the references may point.
    reach: &'a Reach,
    /// What is used later.
    later: &'a Later,
}

/// The cells `name` may point to, or into.
fn cells(reach: &Reach, name: Name) -> impl Iterator<Item = &Cell> {
    let targets = reach.get(&name).into_iter().flatten();
    targets.map(|target| &target.cell)
}

/// One function under an answer.
#[derive(Clone, Copy)]
pub(super) struct Decided<'a> {
    /// The answer.
    pub answer: &'a Answer,
    /// The function.
    pub function: Function,
    /// How many fields into a cell its notes are exact.
    pub exact: usize,
}

impl Decided<'_> {
    /// Whether the name owns its value.
    fn owns(self, name: Name) -> bool {
        self.answer.owns(self.function, name)
    }

    /// Whether reading `region` of `name` may need what is written at `mark`.
    fn reads(self, reach: &Reach, (name, region): (Name, &Region), mark: Mark<'_>) -> bool {
        if self.owns(name) {
            return mark.is_in(name, region);
        }
        let cell = mark.cell();
        cells(reach, name).any(|read| read.meets(&cell))
    }

    /// Whether nothing used later is reached through what one of `sites` took.
    fn outlives(self, at: Moment<'_>, sites: &[Site]) -> bool {
        at.later.names().all(|name| {
            self.owns(name) || !cells(at.reach, name).any(|read| read.is_through(sites))
        })
    }

    /// Whether no name used later needs what is written at `mark`, `but` apart.
    fn unread(self, at: Moment<'_>, mark: Mark<'_>, but: Option<Name>) -> bool {
        at.later
            .iter()
            .all(|(name, region)| Some(name) == but || !self.reads(at.reach, (name, region), mark))
    }

    /// Where `name` may point, or what it owns.
    fn targets(self, reach: &Reach, name: Name) -> BTreeSet<Target> {
        if self.owns(name) {
            BTreeSet::from([Cell::Variable(name).into()])
        } else {
            reach.get(&name).cloned().unwrap_or_default()
        }
    }

    /// Where the references may point after `step`.
    fn advance(self, step: &Step, reach: &mut Reach) {
        let Some(filled) = step.fills().filter(|name| !self.owns(*name)) else {
            return;
        };
        let targets: BTreeSet<Target> = match step {
            Step::Fresh { place, .. } => BTreeSet::from([Cell::Temporary(*place).into()]),
            Step::Site { site, .. } | Step::Part { site, .. } if self.answer.copies(*site) => {
                BTreeSet::from([Cell::Temporary(*site).into()])
            }
            Step::Site { from, path, .. } => {
                let around = self.targets(reach, *from).into_iter();
                around.map(|target| target.at(path, self.exact)).collect()
            }
            Step::Part {
                site,
                to,
                from,
                path,
            } => {
                let mut around = self.targets(reach, *from);
                if !self.owns(*from) {
                    around.insert(Cell::Lent.into());
                }
                let around = around.into_iter();
                around
                    .filter_map(|target| target.behind((path, self.exact), *to, *site))
                    .collect()
            }
            Step::Change(..)
            | Step::Store(..)
            | Step::Look(..)
            | Step::Ends(_)
            | Step::Call { .. } => BTreeSet::new(),
        };
        reach.insert(filled, targets);
    }

    /// Whether `step` has no clash, `at` which it is taken.
    fn fine(self, step: &Step, at: Moment<'_>) -> bool {
        let apart = |mark, but| self.unread(at, mark, Some(but));
        match step {
            Step::Fresh { place, name } => {
                apart(Mark::Variable(*name, WHOLE), *name)
                    && (self.owns(*name) || apart(Mark::Temporary(*place), *name))
            }
            Step::Change(name, path) | Step::Store(name, path) => {
                self.owns(*name) && apart(Mark::Variable(*name, path), *name)
            }
            Step::Look(..) => true,
            Step::Ends(sites) => self.outlives(at, sites),
            Step::Site {
                site,
                to,
                from,
                path,
            } => {
                apart(Mark::Variable(*to, WHOLE), *to)
                    && match (self.owns(*to), self.answer.copies(*site)) {
                        (true, true) | (false, false) => true,
                        (true, false) => {
                            self.owns(*from) && apart(Mark::Variable(*from, path), *to)
                        }
                        (false, true) => apart(Mark::Temporary(*site), *to),
                    }
            }
            Step::Part {
                site,
                to,
                from,
                path,
            } => {
                apart(Mark::Variable(*to, WHOLE), *to)
                    && match (self.owns(*to), self.answer.copies(*site)) {
                        (true, true) => true,
                        // Others hold it too: it is not moved out.
                        (true, false) => false,
                        (false, true) => apart(Mark::Temporary(*site), *to),
                        (false, false) => {
                            let handle = Region::at(path.clone());
                            let guard = Mark::Variable(*to, WHOLE);
                            !self.reads(at.reach, (*from, &handle), guard)
                        }
                    }
            }
            Step::Call { function, args } => args.iter().enumerate().all(|(index, _)| {
                !self.answer.owns(*function, index) || self.gives(args, index, at)
            }),
        }
    }

    /// Whether the argument at `index` can be handed over for good: its name owns
    /// it, and neither a later step nor another argument reads it.
    fn gives(self, args: &[Name], index: usize, at: Moment<'_>) -> bool {
        let Some(given) = args.get(index).copied() else {
            return false;
        };
        let mark = Mark::Variable(given, WHOLE);
        self.owns(given)
            && self.unread(at, mark, None)
            && args.iter().enumerate().all(|(other, name)| {
                other == index || !self.reads(at.reach, (*name, &Region::whole()), mark)
            })
    }

    /// Whether the notes of `body` follow from each other, and none of its steps
    /// has a clash.
    fn settles(self, body: &Body, notes: &Notes) -> bool {
        body.blocks.iter().enumerate().all(|(index, block)| {
            let (Some(live), Some(reach)) = (notes.live.get(index), notes.reach.get(index)) else {
                return false;
            };
            let (first, after) = lives(block, &notes.live);
            let mut points = reach.clone();
            let is_fine = block.steps.iter().zip(&after).all(|(step, later)| {
                let is_fine = self.fine(
                    step,
                    Moment {
                        reach: &points,
                        later,
                    },
                );
                self.advance(step, &mut points);
                is_fine
            });
            is_fine
                && live.includes(&first)
                && block.next.iter().all(|next| {
                    let noted = notes.reach.get(*next).zip(notes.live.get(*next));
                    noted.is_some_and(|(known, used)| has_all(known, used, &points))
                })
        })
    }
}

/// Whether `known` has every target that `points` has for the names `used`.
fn has_all(known: &Reach, used: &Later, points: &Reach) -> bool {
    used.names()
        .filter_map(|name| Some((name, points.get(&name)?)))
        .all(|(name, targets)| {
            let noted = known.get(&name);
            noted.map_or(targets.is_empty(), |all| targets.is_subset(all))
        })
}

/// What is used from the start of `block` on, and after each of its steps, from
/// what is `known` of the blocks.
fn lives(block: &Block, known: &[Later]) -> (Later, Vec<Later>) {
    let mut later = onward(block, known);
    let mut after = Vec::with_capacity(block.steps.len());
    for step in block.steps.iter().rev() {
        after.push(later.clone());
        later.step_back(step);
    }
    after.reverse();
    (later, after)
}

/// What is used from the end of `block` on.
fn onward(block: &Block, known: &[Later]) -> Later {
    let mut later = Later::default();
    for used in block.next.iter().filter_map(|next| known.get(*next)) {
        later.extend(used);
    }
    later
}

impl Uses {
    /// What the paths of `body` use.
    pub(super) fn of(body: &Body) -> Self {
        let starts = Self::starts(body);
        let after = |block: &Block| {
            let mut later = onward(block, &starts);
            let mut used: Vec<Used> = Vec::with_capacity(block.steps.len());
            for step in block.steps.iter().rev() {
                let regions = later.iter();
                used.push(
                    regions
                        .map(|(name, region)| (name, region.clone()))
                        .collect(),
                );
                later.step_back(step);
            }
            used.reverse();
            used
        };
        Self {
            later: body.blocks.iter().map(after).collect(),
            starts,
        }
    }

    /// What each function of `program` uses.
    pub(super) fn of_all(program: &[Body]) -> Vec<Self> {
        program.iter().map(Self::of).collect()
    }

    /// What is used from the start of each block on.
    fn starts(body: &Body) -> Vec<Later> {
        let mut live = vec![Later::default(); body.blocks.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for (index, block) in body.blocks.iter().enumerate().rev() {
                let mut first = onward(block, &live);
                for step in block.steps.iter().rev() {
                    first.step_back(step);
                }
                if let Some(known) = live.get_mut(index) {
                    changed |= known.extend(&first);
                }
            }
        }
        live
    }
}

impl Notes {
    /// The least notes of `body` under an answer, where `live` is what is used from
    /// the start of each block on.
    pub(super) fn of(body: &Body, decided: Decided<'_>, live: Vec<Later>) -> Self {
        let mut notes = Self {
            live,
            reach: vec![Reach::new(); body.blocks.len()],
        };
        let mut changed = true;
        while changed {
            changed = false;
            for (index, block) in body.blocks.iter().enumerate() {
                let mut points = notes.reach.get(index).cloned().unwrap_or_default();
                for step in &block.steps {
                    decided.advance(step, &mut points);
                }
                for next in &block.next {
                    let (Some(known), Some(used)) =
                        (notes.reach.get_mut(*next), notes.live.get(*next))
                    else {
                        continue;
                    };
                    for (name, targets) in used
                        .names()
                        .filter_map(|name| Some((name, points.get(&name)?)))
                    {
                        let noted = known.entry(name).or_default();
                        let before = noted.len();
                        noted.extend(targets.iter().cloned());
                        changed |= noted.len() != before;
                    }
                }
            }
        }
        notes
    }
}

/// Whether `answer` has no clash on any path of the program. `uses` is what each
/// function uses: too little of it is refused, as any notes are.
#[cfg(test)]
pub(super) fn settled(program: &[Body], answer: &Answer, uses: &[Uses]) -> bool {
    settled_to(EXACT_FIELDS, program, answer, uses)
}

/// [`settled`], with notes that are exact up to `exact` fields into a cell. Whether
/// it says yes is right for any number; a small one can miss an answer.
pub(super) fn settled_to(exact: usize, program: &[Body], answer: &Answer, uses: &[Uses]) -> bool {
    program.iter().enumerate().all(|(function, body)| {
        let decided = Decided {
            answer,
            function,
            exact,
        };
        uses.get(function).is_some_and(|known| {
            let notes = Notes::of(body, decided, known.starts.clone());
            decided.settles(body, &notes)
        })
    })
}
