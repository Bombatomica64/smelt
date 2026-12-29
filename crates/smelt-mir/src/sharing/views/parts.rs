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

use super::super::translate::Spot;
use super::super::{Name, Step};
use super::Decided;
use crate::{BlockId, LocalId, MirBody, Operand, Place, Read};

/// The variables each reference of a body refers to, through other references too.
pub(super) type References = BTreeMap<LocalId, BTreeSet<LocalId>>;

/// A block and a statement in it, or its terminator.
pub(super) type At = (BlockId, Option<usize>);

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

    /// The variables that the generated code may move out of where the answer does
    /// not say so, each with where. One that is a reference gives a copy there.
    pub(super) fn given_away(self, row: usize, body: MirBody<'_>) -> Vec<(At, LocalId)> {
        let is_here = |spot: &&Spot| spot.owner == body.owner && !spot.copies;
        let mut moved = BTreeSet::new();
        for (site, spot) in self.model.sites.iter().enumerate() {
            if is_here(&spot) && !self.answer.copies(site) {
                moved.extend(spot.local.map(|local| (spot.block, spot.statement, local)));
            }
        }
        let names = self.model.names.get(row);
        let is_owner = |local: &LocalId| {
            let name = names.and_then(|it| it.get(local));
            name.is_some_and(|it| self.answer.owns(row, *it))
        };
        let mut found = Vec::new();
        for block in body.blocks {
            let mut look = |statement: Option<usize>, operand: &Operand| {
                let Operand::Move(place) = operand else {
                    return;
                };
                let (Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. }) =
                    place
                else {
                    return;
                };
                if is_owner(base) && !moved.contains(&(block.id, statement, *base)) {
                    found.push(((block.id, statement), *base));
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
