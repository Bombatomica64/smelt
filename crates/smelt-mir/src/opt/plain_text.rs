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
//! What a variable is, and how the program is read, is said in [`crate::definitions`].

use std::collections::HashSet;

use super::Pass;
use crate::definitions::{self, Definitions, Follow, Made, Reader, Slot, Source};
use crate::{BodyOwner, BuiltinFn, Callee, ConsoleArgs, Mir, Terminator};

/// See the module docs.
#[derive(Debug, Default)]
pub struct PlainText;

/// Whether a value that is `made` is plain when the variables of `plain` are. What a
/// caller outside the program gives may be any text.
fn is_plain(made: &Made<'_>, plain: &HashSet<Slot>) -> bool {
    match made {
        Made::Of(sources) => sources.iter().all(|source| match source {
            Source::Slot(slot) => plain.contains(slot),
            Source::Text(text) => !text.contains('%'),
            Source::Tested(_) => true,
            Source::Caller => false,
        }),
        Made::Anything => false,
    }
}

/// The plain variables: all, less those with a definition that is not plain, until
/// every one that is left has only plain ones.
fn plain_variables(definitions: &Definitions<'_>) -> HashSet<Slot> {
    let mut plain: HashSet<Slot> = definitions.0.keys().copied().collect();
    loop {
        let kept: HashSet<Slot> = plain
            .iter()
            .copied()
            .filter(|slot| {
                let made = definitions.0.get(slot);
                made.is_some_and(|made| made.iter().all(|one| is_plain(one, &plain)))
            })
            .collect();
        if kept.len() == plain.len() {
            return plain;
        }
        plain = kept;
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
        let plain = plain_variables(&definitions::of_mir(mir, Follow::Characters));
        let mut settled: HashSet<(BodyOwner, usize)> = HashSet::new();
        for body in mir.bodies() {
            let reader = Reader::new(mir, body, Follow::Characters);
            for (index, block) in body.blocks.iter().enumerate() {
                if let Some(call @ Terminator::Call { args, .. }) = &block.terminator
                    && is_formatted(call)
                    && args
                        .first()
                        .is_some_and(|first| is_plain(&reader.operand(first), &plain))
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
