//! The check of an [`Answer`]: `Settled.settled` of the proofs.
//!
//! [`Notes`] say, for the start of every block, which names are used from there
//! on and where each reference may point. [`Notes::of`] finds them; nothing
//! relies on how. [`settled`] walks each block once from its notes, asks that
//! they give the notes of the blocks after it, and that no step has a clash.

use std::collections::BTreeSet;

use super::{Answer, Block, Body, Function, Name, Step};

#[cfg(test)]
mod notes_tests;

/// Where a value is held, of what a function can write itself. A value that a
/// caller lent is held in none of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Cell {
    /// The variable of a name that owns.
    Variable(Name),
    /// The temporary of a place that fills a reference.
    Temporary(usize),
}

/// The names used later.
type Live = BTreeSet<Name>;

/// The references, each with a cell it may point to.
type Reach = BTreeSet<(Name, Cell)>;

/// What is known at the start of each block of a function.
#[derive(Clone, Debug, Default)]
pub(super) struct Notes {
    /// The names whose value some path uses.
    live: Vec<Live>,
    /// Where the references may point.
    reach: Vec<Reach>,
}

/// What is known right after a step.
#[derive(Clone, Copy)]
struct Moment<'a> {
    /// Where the references may point.
    reach: &'a Reach,
    /// The names used later.
    later: &'a Live,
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

    /// Whether `name` may read `cell`.
    fn reads(self, reach: &Reach, name: Name, cell: Cell) -> bool {
        if self.owns(name) {
            Cell::Variable(name) == cell
        } else {
            reach.contains(&(name, cell))
        }
    }

    /// Whether no name used later reads `cell`, `but` apart.
    fn unread(self, at: Moment<'_>, cell: Cell, but: Option<Name>) -> bool {
        at.later
            .iter()
            .all(|name| Some(*name) == but || !self.reads(at.reach, *name, cell))
    }

    /// Where the references may point after `step`.
    fn advance(self, step: &Step, reach: &mut Reach) {
        let Some(filled) = step.fills().filter(|name| !self.owns(*name)) else {
            return;
        };
        let cells: Vec<Cell> = match *step {
            Step::Fresh { place, .. } => vec![Cell::Temporary(place)],
            Step::Site { site, .. } if self.answer.copies(site) => vec![Cell::Temporary(site)],
            Step::Site { from, .. } if self.owns(from) => vec![Cell::Variable(from)],
            Step::Site { from, .. } => reach
                .iter()
                .filter(|(name, _)| *name == from)
                .map(|(_, cell)| *cell)
                .collect(),
            Step::Change(_) | Step::Look(_) | Step::Call { .. } => Vec::new(),
        };
        reach.retain(|(name, _)| *name != filled);
        reach.extend(cells.into_iter().map(|cell| (filled, cell)));
    }

    /// Whether `step` has no clash, `at` which it is taken.
    fn fine(self, step: &Step, at: Moment<'_>) -> bool {
        let apart = |cell, but| self.unread(at, cell, Some(but));
        match step {
            Step::Fresh { place, name } => {
                if self.owns(*name) {
                    apart(Cell::Variable(*name), *name)
                } else {
                    apart(Cell::Temporary(*place), *name)
                }
            }
            Step::Change(name) => self.owns(*name) && apart(Cell::Variable(*name), *name),
            Step::Look(_) => true,
            Step::Site { site, to, from } => match (self.owns(*to), self.answer.copies(*site)) {
                (true, copies) => {
                    apart(Cell::Variable(*to), *to)
                        && (copies || (self.owns(*from) && apart(Cell::Variable(*from), *to)))
                }
                (false, true) => apart(Cell::Temporary(*site), *to),
                (false, false) => true,
            },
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
            && self.unread(at, cell, None)
            && args
                .iter()
                .enumerate()
                .all(|(other, name)| other == index || !self.reads(at.reach, *name, cell))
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
                    notes
                        .reach
                        .get(*next)
                        .is_some_and(|known| points.is_subset(known))
                })
        })
    }
}

/// The names used from the start of `block` on, and those used after each of its
/// steps, from what is `known` of the blocks.
fn lives(block: &Block, known: &[Live]) -> (Live, Vec<Live>) {
    let mut later: Live = block
        .next
        .iter()
        .filter_map(|next| known.get(*next))
        .flatten()
        .copied()
        .collect();
    let mut after = Vec::with_capacity(block.steps.len());
    for step in block.steps.iter().rev() {
        after.push(later.clone());
        if let Some(filled) = step.fills() {
            later.remove(&filled);
        }
        later.extend(step.uses());
    }
    after.reverse();
    (later, after)
}

/// The names used after each step of `body`, by block.
pub(super) fn later_uses(body: &Body) -> Vec<Vec<Vec<Name>>> {
    let live = Notes::live(body);
    let after = |block| lives(block, &live).1;
    body.blocks
        .iter()
        .map(|block| {
            let steps = after(block).into_iter();
            steps.map(|names| names.into_iter().collect()).collect()
        })
        .collect()
}

impl Notes {
    /// The names used from the start of each block on.
    fn live(body: &Body) -> Vec<Live> {
        let mut live = vec![Live::new(); body.blocks.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for (index, block) in body.blocks.iter().enumerate().rev() {
                let (first, _) = lives(block, &live);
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
                        known.extend(points.iter().copied());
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
