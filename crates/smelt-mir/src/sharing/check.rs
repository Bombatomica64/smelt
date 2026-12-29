//! The check of an [`Answer`]: `Settled.settled` of the proofs.
//!
//! [`Notes`] say, for the start of every block, what is used from there on and where each reference may point. [`Notes::of`] finds them; nothing
//! relies on how. [`settled`] walks each block once from its notes, asks that
//! they give the notes of the blocks after it, and that no step has a clash.

use std::collections::BTreeSet;
use std::rc::Rc;

use super::region::{Later, Region};
use super::{Answer, Block, Body, Function, Name, Path, Site, Step, WHOLE};

#[cfg(test)]
mod notes_tests;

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
    /// The part of what is here at `path`.
    pub(super) fn at(self, path: &Path) -> Self {
        path.iter().fold(self, |around, field| match around {
            Self::Lent => Self::Lent,
            Self::Variable(_) | Self::Temporary(_) | Self::Inside { .. } | Self::Kept { .. } => {
                Self::Inside {
                    field: *field,
                    around: Rc::new(around),
                }
            }
        })
    }

    /// Whether `other` is this cell, or a part of what is in it.
    fn covers(&self, other: &Self) -> bool {
        self == other || matches!(other, Self::Inside { around, .. } if self.covers(around))
    }

    /// Whether what is read in this cell needs `other` to stay as it is. It is
    /// part of whatever is around it. What is behind a handle needs its guard, and
    /// the handle with everything that needs.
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

    /// Whether it is reached through what one of `sites` took.
    pub(super) fn is_through(&self, sites: &[Site]) -> bool {
        match self {
            Self::Kept { site, within, .. } => sites.contains(site) || within.is_through(sites),
            Self::Inside { around, .. } => around.is_through(sites),
            Self::Variable(_) | Self::Temporary(_) | Self::Lent => false,
        }
    }

    /// What `guard` takes at `site` from behind the handle that is the part of
    /// what is here at `path`. `None` where it is reached through `guard` itself:
    /// that is a clash, and without an end in a loop.
    pub(super) fn part(self, path: &Path, guard: Name, site: Site) -> Option<Self> {
        (!self.meets(&Self::Variable(guard))).then(|| Self::Kept {
            guard,
            site,
            within: Rc::new(self.at(path)),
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

    /// Whether the owner of `region` holds some of it there.
    pub(super) fn is_in(self, region: &Region) -> bool {
        match self {
            Self::Variable(name, path) => region.name == name && region.hits(path),
            Self::Temporary(_) => false,
        }
    }
}

/// The references, each with a cell it may point to.
type Reach = BTreeSet<(Name, Cell)>;

/// What is known at the start of each block of a function.
#[derive(Clone, Debug, Default)]
pub(super) struct Notes {
    /// What some path uses.
    live: Vec<Later>,
    /// Where the references may point.
    reach: Vec<Reach>,
}

/// What is known right after a step.
#[derive(Clone, Copy)]
struct Moment<'a> {
    /// Where the references may point.
    reach: &'a Reach,
    /// What is used later.
    later: &'a Later,
}

/// The cells `name` may point to.
fn cells(reach: &Reach, name: Name) -> impl Iterator<Item = &Cell> {
    reach
        .range((name, Cell::Variable(0))..)
        .take_while(move |(other, _)| *other == name)
        .map(|(_, cell)| cell)
}

/// One function under an answer.
#[derive(Clone, Copy)]
pub(super) struct Decided<'a> {
    /// The answer.
    pub answer: &'a Answer,
    /// The function.
    pub function: Function,
}

impl Decided<'_> {
    /// Whether the name owns its value.
    fn owns(self, name: Name) -> bool {
        self.answer.owns(self.function, name)
    }

    /// Whether reading `region` may need what is written at `mark`.
    fn reads(self, reach: &Reach, region: &Region, mark: Mark<'_>) -> bool {
        if self.owns(region.name) {
            return mark.is_in(region);
        }
        let cell = mark.cell();
        cells(reach, region.name).any(|read| read.meets(&cell))
    }

    /// Whether nothing used later is reached through what one of `sites` took.
    fn outlives(self, at: Moment<'_>, sites: &[Site]) -> bool {
        at.later.iter().all(|Region { name, .. }| {
            self.owns(*name) || !cells(at.reach, *name).any(|read| read.is_through(sites))
        })
    }

    /// Whether no name used later needs what is written at `mark`, `but` apart.
    fn unread(self, at: Moment<'_>, mark: Mark<'_>, but: Option<Name>) -> bool {
        at.later
            .iter()
            .all(|region| Some(region.name) == but || !self.reads(at.reach, region, mark))
    }

    /// Where the references may point after `step`.
    fn advance(self, step: &Step, reach: &mut Reach) {
        let Some(filled) = step.fills().filter(|name| !self.owns(*name)) else {
            return;
        };
        let cells: Vec<Cell> = match *step {
            Step::Fresh { place, .. } => vec![Cell::Temporary(place)],
            Step::Site { site, .. } if self.answer.copies(site) => vec![Cell::Temporary(site)],
            Step::Site { from, ref path, .. } if self.owns(from) => {
                vec![Cell::Variable(from).at(path)]
            }
            Step::Site { from, ref path, .. } => {
                let around = cells(reach, from).cloned();
                around.map(|cell| cell.at(path)).collect()
            }
            Step::Part { site, .. } if self.answer.copies(site) => vec![Cell::Temporary(site)],
            Step::Part {
                site,
                to,
                from,
                ref path,
            } => {
                let within: Vec<Cell> = if self.owns(from) {
                    vec![Cell::Variable(from)]
                } else {
                    let lent = std::iter::once(Cell::Lent);
                    lent.chain(cells(reach, from).cloned()).collect()
                };
                let parts = within.into_iter();
                parts.filter_map(|cell| cell.part(path, to, site)).collect()
            }
            Step::Change(..)
            | Step::Store(..)
            | Step::Look(..)
            | Step::Ends(_)
            | Step::Call { .. } => Vec::new(),
        };
        reach.retain(|(name, _)| *name != filled);
        reach.extend(cells.into_iter().map(|cell| (filled, cell)));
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
                            let handle = Region::at(*from, path.clone());
                            !self.reads(at.reach, &handle, Mark::Variable(*to, WHOLE))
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
                other == index || !self.reads(at.reach, &Region::whole(*name), mark)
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
                    notes
                        .reach
                        .get(*next)
                        .is_some_and(|known| points.is_subset(known))
                })
        })
    }
}

/// What is used from the start of `block` on, and after each of its steps, from
/// what is `known` of the blocks.
fn lives(block: &Block, known: &[Later]) -> (Later, Vec<Later>) {
    let mut later = Later::default();
    for used in block.next.iter().filter_map(|next| known.get(*next)) {
        later.extend(used);
    }
    let mut after = Vec::with_capacity(block.steps.len());
    for step in block.steps.iter().rev() {
        after.push(later.clone());
        later.before(step);
    }
    after.reverse();
    (later, after)
}

/// What is used after each step of `body`, by block.
pub(super) fn later_uses(body: &Body) -> Vec<Vec<Later>> {
    let live = Notes::live(body);
    let after = |block| lives(block, &live).1;
    body.blocks.iter().map(after).collect()
}

impl Notes {
    /// What is used from the start of each block on.
    fn live(body: &Body) -> Vec<Later> {
        let mut live = vec![Later::default(); body.blocks.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for (index, block) in body.blocks.iter().enumerate().rev() {
                let (first, _) = lives(block, &live);
                if let Some(known) = live.get_mut(index)
                    && !known.includes(&first)
                {
                    known.extend(&first);
                    changed = true;
                }
            }
        }
        live
    }

    /// The least notes of `body` under an answer.
    pub(super) fn of(body: &Body, decided: Decided<'_>) -> Self {
        let mut notes = Self {
            live: Self::live(body),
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
                    if let Some(known) = notes.reach.get_mut(*next) {
                        let before = known.len();
                        known.extend(points.iter().cloned());
                        changed |= known.len() != before;
                    }
                }
            }
        }
        notes
    }
}

/// Whether `answer` has no clash on any path of the program.
pub(super) fn settled(program: &[Body], answer: &Answer) -> bool {
    program.iter().enumerate().all(|(function, body)| {
        let decided = Decided { answer, function };
        decided.settles(body, &Notes::of(body, decided))
    })
}
