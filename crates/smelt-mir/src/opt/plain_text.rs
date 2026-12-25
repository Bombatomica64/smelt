//! Which texts hold no `%`, over the whole program.
//!
//! `console.log(first, ..)` reads `first` as a format when it is a string with a
//! directive (`"%s: %d"`). A call whose first text provably holds no `%` prints its
//! arguments one by one, and a program with only such calls carries no formatter.
//!
//! A value is *plain* when it is a primitive whose text holds no `%`. The program is
//! read as definitions ([`Definitions`]): each says that a variable takes a value whose
//! characters are those of some other variables, besides characters that are no `%`.
//! The plain variables are the largest set in which every definition of a member names
//! members alone. Which path is taken, how often a loop runs and in which order the
//! assignments come does not matter, so one set holds for the whole run
//! (`plain_sound` in `proofs/src/Plain.antt`).
//!
//! A variable is a local, what a function returns, or a module's `let`
//! ([`definitions`]). A property is none: whoever writes it is not followed.

use std::collections::{HashMap, HashSet};

use super::Pass;
use crate::{BodyOwner, BuiltinFn, Callee, ConsoleArgs, FuncId, LocalId, Mir, Terminator};
use definitions::Reader;

mod definitions;

/// See the module docs.
#[derive(Debug, Default)]
pub struct PlainText;

/// A variable whose values are followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    /// A local of a body.
    Local(BodyOwner, LocalId),
    /// What a function returns, or what the promise it returns settles to.
    Answer(FuncId),
    /// A module-level `let`, by its index.
    Global(u32),
}

/// Where the `%` of a value can come from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Made {
    /// Only from these variables: from nowhere when there is none.
    Of(Vec<Slot>),
    /// From anywhere.
    Anything,
}

impl Made {
    /// A value that is plain.
    const PLAIN: Self = Self::Of(Vec::new());

    /// A value whose characters are those of `self` and of `other`.
    fn with(self, other: Self) -> Self {
        match (self, other) {
            (Self::Of(mut slots), Self::Of(more)) => {
                slots.extend(more);
                Self::Of(slots)
            }
            (Self::Anything, _) | (_, Self::Anything) => Self::Anything,
        }
    }

    /// Whether the value is plain when the variables of `plain` are.
    fn is_plain(&self, plain: &HashSet<Slot>) -> bool {
        match self {
            Self::Of(slots) => slots.iter().all(|slot| plain.contains(slot)),
            Self::Anything => false,
        }
    }
}

/// Every definition of every variable. One without a definition is given its value
/// where nothing sees it.
#[derive(Debug, Default)]
struct Definitions(HashMap<Slot, Vec<Made>>);

impl Definitions {
    /// `slot` may be given a value that is `made`.
    fn add(&mut self, slot: Slot, made: Made) {
        self.0.entry(slot).or_default().push(made);
    }

    /// The plain variables: all, less those with a definition that is not plain,
    /// until every one that is left has only plain ones.
    fn plain(&self) -> HashSet<Slot> {
        let mut plain: HashSet<Slot> = self.0.keys().copied().collect();
        loop {
            let kept: HashSet<Slot> = plain
                .iter()
                .copied()
                .filter(|slot| {
                    self.0
                        .get(slot)
                        .is_some_and(|made| made.iter().all(|one| one.is_plain(&plain)))
                })
                .collect();
            if kept.len() == plain.len() {
                return plain;
            }
            plain = kept;
        }
    }
}

/// Whether `terminator` is a `console` call that looks for a format.
const fn is_formatted(terminator: &Terminator) -> bool {
    matches!(
        terminator,
        Terminator::Call {
            callee: Callee::Builtin(BuiltinFn::ConsoleLog {
                args: ConsoleArgs::Format,
                ..
            }),
            ..
        }
    )
}

impl Pass for PlainText {
    fn run(&self, mir: &mut Mir) -> bool {
        if !mir.bodies().any(|body| {
            let mut terminators = body.blocks.iter().filter_map(|it| it.terminator.as_ref());
            terminators.any(is_formatted)
        }) {
            return false;
        }
        let plain = definitions::of_mir(mir).plain();
        let mut settled: HashSet<(BodyOwner, usize)> = HashSet::new();
        for body in mir.bodies() {
            let reader = Reader::new(mir, body);
            for (index, block) in body.blocks.iter().enumerate() {
                if let Some(call @ Terminator::Call { args, .. }) = &block.terminator
                    && is_formatted(call)
                    && args
                        .first()
                        .is_some_and(|first| reader.operand(first).is_plain(&plain))
                {
                    settled.insert((body.owner, index));
                }
            }
        }
        for body in mir.bodies_mut() {
            let owner = body.owner;
            for (index, block) in body.blocks.iter_mut().enumerate() {
                if settled.contains(&(owner, index))
                    && let Some(Terminator::Call {
                        callee: Callee::Builtin(BuiltinFn::ConsoleLog { args, .. }),
                        ..
                    }) = &mut block.terminator
                {
                    *args = ConsoleArgs::Printed;
                }
            }
        }
        !settled.is_empty()
    }
}

#[cfg(test)]
mod tests;
