//! The check of an [`Answer`]: `Settled.settled` of the proofs.
//!
//! [`Notes`] say, for the start of every block, which names are used from there
//! on and where each of them that is a reference may point. [`Notes::of`] finds
//! them; nothing relies on how. [`settled`] walks each block once from its notes,
//! asks that they give the notes of the blocks after it, and that no step has a
//! clash.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::{Answer, Block, Body, Function, Name, Site, Step};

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
    /// The part that a guard took of what is in another cell.
    Kept {
        /// The guard.
        guard: Name,
        /// The site.
        site: Site,
        /// The cell it was reached through.
        within: Rc<Self>,
    },
}

impl Cell {
    /// Whether what is read in this cell needs `other` to stay as it is. A part
    /// needs its guard, and whatever the guard was taken from.
    pub(super) fn rests(&self, other: &Self) -> bool {
        match self {
            Self::Kept { guard, within, .. } => {
                *other == Self::Variable(*guard) || within.rests(other)
            }
            Self::Variable(_) | Self::Temporary(_) | Self::Lent => self == other,
        }
    }

    /// Whether it is a part that one of `sites` took, or is reached through one.
    pub(super) fn is_through(&self, sites: &[Site]) -> bool {
        match self {
            Self::Kept { site, within, .. } => sites.contains(site) || within.is_through(sites),
            Self::Variable(_) | Self::Temporary(_) | Self::Lent => false,
        }
    }

    /// The part of what is here that `guard` takes at `site`. `None` where it is
    /// reached through `guard` itself: that is a clash, and without an end in a
    /// loop.
    pub(super) fn part(self, guard: Name, site: Site) -> Option<Self> {
        (!self.rests(&Self::Variable(guard))).then(|| Self::Kept {
            guard,
            site,
            within: Rc::new(self),
        })
    }
}

/// The names used later.
pub(super) type Live = BTreeSet<Name>;

/// The references, each with the cells it may point to.
type Reach = BTreeMap<Name, BTreeSet<Cell>>;

/// What is known at the start of each block of a function.
#[derive(Clone, Debug, Default)]
pub(super) struct Notes {
    /// The names whose value some path uses.
    live: Vec<Live>,
    /// Where the references may point that some path uses. Without the others
    /// they stay small in a long function.
    reach: Vec<Reach>,
}

/// The names that some path uses. No answer changes them.
#[derive(Clone, Debug, Default)]
pub(super) struct Uses {
    /// From the start of each block on.
    pub starts: Vec<Live>,
    /// After each step, by block.
    pub later: Vec<Vec<Vec<Name>>>,
}

/// What is known right after a step.
#[derive(Clone, Copy)]
struct Moment<'a> {
    /// Where the references may point.
    reach: &'a Reach,
    /// The names used later.
    later: &'a Live,
}

/// The cells `name` may point to.
fn cells(reach: &Reach, name: Name) -> impl Iterator<Item = &Cell> {
    reach.get(&name).into_iter().flatten()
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

    /// Whether what `name` reads may need `cell`.
    fn reads(self, reach: &Reach, name: Name, cell: &Cell) -> bool {
        if self.owns(name) {
            Cell::Variable(name) == *cell
        } else {
            cells(reach, name).any(|read| read.rests(cell))
        }
    }

    /// Whether no name used later reads a part that one of `sites` took.
    fn outlives(self, at: Moment<'_>, sites: &[Site]) -> bool {
        at.later.iter().all(|name| {
            self.owns(*name) || !cells(at.reach, *name).any(|read| read.is_through(sites))
        })
    }

    /// Whether no name used later reads `cell`, `but` apart.
    fn unread(self, at: Moment<'_>, cell: &Cell, but: Option<Name>) -> bool {
        at.later
            .iter()
            .all(|name| Some(*name) == but || !self.reads(at.reach, *name, cell))
    }

    /// Where the references may point after `step`.
    fn advance(self, step: &Step, reach: &mut Reach) {
        let Some(filled) = step.fills().filter(|name| !self.owns(*name)) else {
            return;
        };
        let cells: BTreeSet<Cell> = match *step {
            Step::Fresh { place, .. } => BTreeSet::from([Cell::Temporary(place)]),
            Step::Site { site, .. } | Step::Part { site, .. } if self.answer.copies(site) => {
                BTreeSet::from([Cell::Temporary(site)])
            }
            Step::Site { from, .. } if self.owns(from) => BTreeSet::from([Cell::Variable(from)]),
            Step::Site { from, .. } => reach.get(&from).cloned().unwrap_or_default(),
            Step::Part { site, to, from, .. } => {
                let within: Vec<Cell> = if self.owns(from) {
                    vec![Cell::Variable(from)]
                } else {
                    let lent = std::iter::once(Cell::Lent);
                    lent.chain(cells(reach, from).cloned()).collect()
                };
                let parts = within.into_iter();
                parts.filter_map(|cell| cell.part(to, site)).collect()
            }
            Step::Change(..) | Step::Look(..) | Step::Ends(_) | Step::Call { .. } => {
                BTreeSet::new()
            }
        };
        reach.insert(filled, cells);
    }

    /// Whether `step` has no clash, `at` which it is taken.
    fn fine(self, step: &Step, at: Moment<'_>) -> bool {
        let apart = |cell: Cell, but| self.unread(at, &cell, Some(but));
        match step {
            Step::Fresh { place, name } => {
                apart(Cell::Variable(*name), *name)
                    && (self.owns(*name) || apart(Cell::Temporary(*place), *name))
            }
            Step::Change(name, _) => self.owns(*name) && apart(Cell::Variable(*name), *name),
            Step::Look(..) => true,
            Step::Ends(sites) => self.outlives(at, sites),
            Step::Site { site, to, from } => {
                apart(Cell::Variable(*to), *to)
                    && match (self.owns(*to), self.answer.copies(*site)) {
                        (true, true) | (false, false) => true,
                        (true, false) => self.owns(*from) && apart(Cell::Variable(*from), *to),
                        (false, true) => apart(Cell::Temporary(*site), *to),
                    }
            }
            Step::Part { site, to, from, .. } => {
                apart(Cell::Variable(*to), *to)
                    && match (self.owns(*to), self.answer.copies(*site)) {
                        (true, true) => true,
                        // Others keep the part: it is not moved out.
                        (true, false) => false,
                        (false, true) => apart(Cell::Temporary(*site), *to),
                        (false, false) => !self.reads(at.reach, *from, &Cell::Variable(*to)),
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
        let cell = Cell::Variable(given);
        self.owns(given)
            && self.unread(at, &cell, None)
            && args
                .iter()
                .enumerate()
                .all(|(other, name)| other == index || !self.reads(at.reach, *name, &cell))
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
                && first.is_subset(live)
                && block.next.iter().all(|next| {
                    let known = notes.reach.get(*next).zip(notes.live.get(*next));
                    known.is_some_and(|(known, used)| has_all(known, used, &points))
                })
        })
    }
}

/// Whether `known` has every cell that `points` has for the names `used`.
fn has_all(known: &Reach, used: &Live, points: &Reach) -> bool {
    used.iter()
        .filter_map(|name| Some((name, points.get(name)?)))
        .all(|(name, cells)| {
            let noted = known.get(name);
            noted.map_or(cells.is_empty(), |noted| cells.is_subset(noted))
        })
}

/// The names used from the start of `block` on, and those used after each of its
/// steps, from what is `known` of the blocks.
fn lives(block: &Block, known: &[Live]) -> (Live, Vec<Live>) {
    let mut later = onward(block, known);
    let mut after = Vec::with_capacity(block.steps.len());
    for step in block.steps.iter().rev() {
        after.push(later.clone());
        step_back(step, &mut later);
    }
    after.reverse();
    (later, after)
}

/// The names used from the end of `block` on.
fn onward(block: &Block, known: &[Live]) -> Live {
    let next = block.next.iter().filter_map(|next| known.get(*next));
    next.flatten().copied().collect()
}

/// Makes the names used after `step` those used from it on.
fn step_back(step: &Step, later: &mut Live) {
    if let Some(filled) = step.fills() {
        later.remove(&filled);
    }
    later.extend(step.uses());
}

impl Uses {
    /// The names that the paths of `body` use.
    pub(super) fn of(body: &Body) -> Self {
        let starts = Self::starts(body);
        let after = |block| {
            let steps = lives(block, &starts).1.into_iter();
            steps.map(|names| names.into_iter().collect()).collect()
        };
        Self {
            later: body.blocks.iter().map(after).collect(),
            starts,
        }
    }

    /// The names that each function of `program` uses.
    pub(super) fn of_all(program: &[Body]) -> Vec<Self> {
        program.iter().map(Self::of).collect()
    }

    /// The names used from the start of each block on.
    fn starts(body: &Body) -> Vec<Live> {
        let mut live = vec![Live::new(); body.blocks.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for (index, block) in body.blocks.iter().enumerate().rev() {
                let mut first = onward(block, &live);
                for step in block.steps.iter().rev() {
                    step_back(step, &mut first);
                }
                if let Some(known) = live.get_mut(index)
                    && *known != first
                {
                    *known = first;
                    changed = true;
                }
            }
        }
        live
    }
}

impl Notes {
    /// The least notes of `body` under an answer, where the names `live` are used
    /// from the start of each block on.
    pub(super) fn of(body: &Body, decided: Decided<'_>, live: Vec<Live>) -> Self {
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
                    for (name, cells) in used
                        .iter()
                        .filter_map(|name| Some((name, points.get(name)?)))
                    {
                        let noted = known.entry(*name).or_default();
                        let before = noted.len();
                        noted.extend(cells.iter().cloned());
                        changed |= noted.len() != before;
                    }
                }
            }
        }
        notes
    }
}

/// Whether `answer` has no clash on any path of the program. `uses` are the names
/// that each function uses: too few of them are refused, as any notes are.
pub(super) fn settled(program: &[Body], answer: &Answer, uses: &[Uses]) -> bool {
    program.iter().enumerate().all(|(function, body)| {
        let decided = Decided { answer, function };
        uses.get(function).is_some_and(|known| {
            let notes = Notes::of(body, decided, known.starts.clone());
            decided.settles(body, &notes)
        })
    })
}
