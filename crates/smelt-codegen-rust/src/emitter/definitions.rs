//! What each local of a body is given, found in one pass.
//!
//! Many questions about a local ask for the statements that define it, or for the
//! locals given a part of it. A scan of the body for each makes a long function slow
//! to emit.

use super::taken_captures::StatementPlace;
use super::*;

/// The statements that define each local of a body, and what is read out of each.
#[derive(Debug, Default)]
pub(super) struct Definitions {
    /// The statements that define a local, by the block's position and the
    /// statement's in it, in the order of the body.
    statements: HashMap<LocalId, Vec<(usize, usize)>>,
    /// The locals given a local's value, or a part of it.
    read_out: HashMap<LocalId, Vec<LocalId>>,
}

impl Definitions {
    /// The definitions of `function`.
    fn of(function: &MirFunction) -> Self {
        let mut found = Self::default();
        for (row, block) in function.blocks.iter().enumerate() {
            for (at, statement) in block.statements.iter().enumerate() {
                let Some(local) = statement.defs() else {
                    continue;
                };
                found.statements.entry(local).or_default().push((row, at));
                if let Some(base) = statement.value().and_then(base_of) {
                    found.read_out.entry(base).or_default().push(local);
                }
            }
        }
        found
    }
}

/// The operand that `value` reads, and the item of a tuple it takes out of it.
pub(super) fn read_of(value: &Rvalue) -> Option<(&Place, Option<usize>)> {
    if let Rvalue::Use(operand) = value {
        return Some((operand.place()?, None));
    }
    let Rvalue::TupleIndex { tuple, index } = value else {
        return None;
    };
    Some((tuple.place()?, Some(*index)))
}

/// The local that `value` is read out of.
pub(super) fn base_of(value: &Rvalue) -> Option<LocalId> {
    let place = if let Rvalue::PresentValue { value: operand, .. } = value {
        operand.place()?
    } else {
        read_of(value)?.0
    };
    match place {
        Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. } => Some(*base),
        Place::Global { .. } => None,
    }
}

impl FunctionEmitter<'_> {
    /// The definitions of this body.
    fn definitions(&self) -> &Definitions {
        let known = &self.caches.definitions;
        known.get_or_init(|| Definitions::of(self.function))
    }

    /// The statements that define `local`, each with its place.
    pub(super) fn definitions_of(
        &self,
        local: LocalId,
    ) -> impl Iterator<Item = (StatementPlace, &Statement)> {
        let found = self.definitions().statements.get(&local);
        found.into_iter().flatten().filter_map(|(row, at)| {
            let block = self.function.blocks.get(*row)?;
            let place = StatementPlace {
                block: block.id,
                statement: *at,
            };
            Some((place, block.statements.get(*at)?))
        })
    }

    /// The values assigned to `local`.
    pub(super) fn assigned_to(&self, local: LocalId) -> impl Iterator<Item = &Rvalue> {
        self.definitions_of(local)
            .filter_map(|(_, statement)| statement.value())
    }

    /// The locals given the value of `base`, or a part of it.
    pub(super) fn read_out_of(&self, base: LocalId) -> impl Iterator<Item = LocalId> {
        let found = self.definitions().read_out.get(&base);
        found.into_iter().flatten().copied()
    }
}
