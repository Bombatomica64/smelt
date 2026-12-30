//! The locals that refer to a variable, or to a part of one: `let name = &user.name;`.
//!
//! The answer says that the variable keeps its value for as long as one is used. The
//! generated code goes by two more rules, and a local that breaks one is
//! [`Refused`](super::Refused):
//!
//! - it has no owned value to refer to where the answer gives the local a copy;
//! - the program moves a variable where it reads it last. The answer copies there,
//!   if the variable is still referred to, and nothing carries that over.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::super::check::EXACT_FIELDS;
use super::super::{Name, Path, Step};
use super::{At, Decided};
use crate::{LocalId, MirBody, Operand, Place, Read};

/// The variables each reference of a body refers to, through other references too.
pub(super) type References = BTreeMap<LocalId, BTreeSet<LocalId>>;

/// A part of the value that a name holds.
pub(super) type PlaceIn = (Name, Path);

/// The parts of variables that each reference of a body may refer to.
pub(super) type Places = BTreeMap<LocalId, BTreeSet<PlaceIn>>;

impl Decided<'_> {
    /// The locals of the body at `row` that refer to a variable. `lent` has the
    /// locals that are references, by name.
    ///
    /// The locals that are given a copy somewhere, if there are any.
    pub(super) fn references(
        self,
        row: usize,
        lent: &HashMap<Name, LocalId>,
    ) -> Result<References, Vec<LocalId>> {
        let (Some(names), Some(body)) = (self.model.names.get(row), self.model.program.get(row))
        else {
            return Ok(References::new());
        };
        let locals: HashMap<Name, LocalId> = names.iter().map(|(it, name)| (*name, *it)).collect();
        let mut found = References::new();
        let mut copied = Vec::new();
        for step in body.blocks.iter().flat_map(|block| &block.steps) {
            let Step::Site { site, to, from, .. } = step else {
                continue;
            };
            let Some(local) = lent.get(to) else {
                continue;
            };
            if self.answer.copies(*site) {
                copied.push(*local);
            }
            let known = found.entry(*local).or_default();
            known.extend(locals.get(from));
        }
        if copied.is_empty() {
            Ok(rooted(&found))
        } else {
            Err(copied)
        }
    }

    /// Where in which variables the references of the body at `row`, `lent`, refer to,
    /// also through each other.
    pub(super) fn places(self, row: usize, lent: &HashMap<Name, LocalId>) -> Places {
        let mut sources = BTreeMap::<Name, Vec<_>>::new();
        let body = self.model.program.get(row).into_iter();
        for step in body.flat_map(|it| &it.blocks).flat_map(|it| &it.steps) {
            if let Step::Site { to, from, path, .. } = step
                && lent.contains_key(to)
            {
                sources.entry(*to).or_default().push((*from, path));
            }
        }
        let reached = |name: Name| {
            let mut seen = BTreeSet::new();
            let mut open = vec![(name, Path::new())];
            while let Some((next, within)) = open.pop() {
                if seen.contains(&(next, within.clone())) {
                    continue;
                }
                for (from, path) in sources.get(&next).into_iter().flatten() {
                    let fields = path.iter().chain(&within).take(EXACT_FIELDS);
                    open.push((*from, fields.copied().collect()));
                }
                seen.insert((next, within));
            }
            seen.retain(|(root, _)| !sources.contains_key(root));
            seen
        };
        let found = lent.iter().map(|(name, local)| (*local, reached(*name)));
        found.collect()
    }

    /// The parts of variables that the answer moves out of them in the body at `row`,
    /// each with where: a terminator comes after the last statement.
    pub(super) fn moved_parts(self, row: usize, body: MirBody<'_>) -> Vec<(At, PlaceIn)> {
        let positions = body.positions();
        let steps = self.model.program.get(row).into_iter();
        let moved = steps
            .flat_map(|it| &it.blocks)
            .flat_map(|it| &it.steps)
            .filter_map(|step| {
                let Step::Site {
                    site,
                    to,
                    from,
                    path,
                } = step
                else {
                    return None;
                };
                let takes = !self.answer.copies(*site)
                    && self.answer.owns(row, *to)
                    && self.answer.owns(row, *from);
                let spot = self.model.sites.get(*site).filter(|_| takes)?;
                let position = *positions.get(&spot.block)?;
                let end = body.blocks.get(position)?.statements.len();
                Some((
                    (position, spot.statement.unwrap_or(end)),
                    (*from, path.clone()),
                ))
            });
        moved.collect()
    }

    /// The variables that the generated code may move out of where the answer does
    /// not say so, each with where: a terminator comes after the last statement. One
    /// that is a reference gives a copy there.
    pub(super) fn given_away(self, row: usize, body: MirBody<'_>) -> Vec<(At, LocalId)> {
        let blocks = self.model.program.get(row).map(|it| it.blocks.as_slice());
        let steps = blocks.into_iter().flatten().flat_map(|block| &block.steps);
        let moved: BTreeSet<_> = steps
            .filter_map(Step::hands)
            .filter(|(site, ..)| !self.answer.copies(*site))
            .filter_map(|(site, ..)| self.model.sites.get(site))
            .filter(|spot| !spot.copies)
            .filter_map(|spot| Some((spot.block, spot.statement, spot.local?)))
            .collect();
        let names = self.model.names.get(row);
        let is_owner = |local: &LocalId| {
            let name = names.and_then(|it| it.get(local));
            name.is_some_and(|it| self.answer.owns(row, *it))
        };
        let mut found = Vec::new();
        for (position, block) in body.blocks.iter().enumerate() {
            let end = block.statements.len();
            let mut look = |statement: Option<usize>, operand: &Operand| {
                let Operand::Move(Place::Local(base)) = operand else {
                    return;
                };
                if is_owner(base) && !moved.contains(&(block.id, statement, *base)) {
                    found.push(((position, statement.unwrap_or(end)), *base));
                }
            };
            for (index, statement) in block.statements.iter().enumerate() {
                statement.reads(|read| {
                    if let Read::Operand(operand) = read {
                        look(Some(index), operand);
                    }
                });
            }
            if let Some(terminator) = &block.terminator {
                terminator.reads(|operand| look(None, operand));
            }
        }
        found
    }
}

/// `sources`, each with the variables at the end of the way instead of the
/// references on it.
fn rooted(sources: &References) -> References {
    let roots = |from: &BTreeSet<LocalId>| {
        let mut seen = BTreeSet::new();
        let mut open: Vec<LocalId> = from.iter().copied().collect();
        while let Some(next) = open.pop() {
            if seen.insert(next) {
                open.extend(sources.get(&next).into_iter().flatten().copied());
            }
        }
        seen.retain(|local| !sources.contains_key(local));
        seen
    };
    sources
        .iter()
        .map(|(local, from)| (*local, roots(from)))
        .collect()
}
