//! Which texts hold no `%`, over the whole program.
//!
//! `console.log(first, ..)` reads `first` as a format when it is a string with a
//! directive (`"%s: %d"`). A call whose first text provably holds no `%` prints its
//! arguments one by one, and a program with only such calls carries no formatter.
//!
//! A value is *plain* when it is a primitive whose text holds no `%`. The program is
//! read as definitions ([`Definitions`]): each says that a place takes a value whose
//! characters are those of some other places, besides characters that are no `%`.
//! The plain places are the largest set in which every definition of a member names
//! members alone. Which path is taken, how often a loop runs and in which order the
//! assignments come does not matter, so one set holds for the whole run
//! (`plain_sound` in `proofs/src/Plain.antt`).
//!
//! What a place is, and how the program is read, is said in [`crate::places`] and
//! [`crate::definitions`].

use std::collections::{HashMap, HashSet};

use super::Pass;
use crate::definitions::{Definitions, Follow, Reader, Value};
use crate::places::PlaceId;
use crate::{BodyOwner, BuiltinFn, Callee, ConsoleArgs, Mir, Terminator};

/// See the module docs.
#[derive(Debug, Default)]
pub struct PlainText;

/// Whether `value` is plain when every text is that is in none of the places `marked`.
fn is_plain(value: &Value<'_>, found: &Definitions<'_>, marked: &HashSet<PlaceId>) -> bool {
    let places = &found.places;
    match value {
        Value::At(seen) => {
            let place = places.root(places.place_of(seen));
            // A text beside other values is in a part. Without one nothing gave it any.
            let mut parts = places.graph.parts(place);
            places.is_primitive(seen)
                && !marked.contains(&place)
                && !parts.any(|part| marked.contains(&places.root(part)))
        }
        Value::Text(text) => !text.contains('%'),
        Value::Any(several) => several.iter().all(|one| is_plain(one, found, marked)),
        Value::Tested(..) | Value::Nothing => true,
        Value::Unknown => false,
    }
}

/// The places whose text may hold a `%`: those with a definition that does, and every
/// one that is given what is in one. The rest are plain.
fn marked_places(found: &Definitions<'_>) -> HashSet<PlaceId> {
    let places = &found.places;
    let mut takers = HashMap::<PlaceId, Vec<PlaceId>>::new();
    for (from, to) in &places.given {
        takers
            .entry(places.root(*from))
            .or_default()
            .push(places.root(*to));
    }
    let texts = found.texts.iter();
    let written = texts.filter_map(|(place, text)| text.contains('%').then_some(*place));
    // What a caller outside the program gives may be any text.
    let outside = found.outside.iter().map(|(place, _)| *place);
    let mut open: Vec<_> = written
        .chain(outside)
        .chain(places.open_texts())
        .map(|place| places.root(place))
        .collect();
    let mut marked = HashSet::new();
    while let Some(place) = open.pop() {
        if marked.insert(place) {
            open.extend(takers.get(&place).into_iter().flatten());
        }
    }
    marked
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
        let mut found = Definitions::of(mir, Follow::Characters);
        let marked = marked_places(&found);
        let mut settled: HashSet<(BodyOwner, usize)> = HashSet::new();
        for body in mir.bodies() {
            for (index, block) in body.blocks.iter().enumerate() {
                if let Some(call @ Terminator::Call { args, .. }) = &block.terminator
                    && is_formatted(call)
                    && let Some(first) = args.first()
                {
                    let value =
                        Reader::new(mir, body, Follow::Characters, &mut found).operand(first);
                    if is_plain(&value, &found, &marked) {
                        settled.insert((body.owner, index));
                    }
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
