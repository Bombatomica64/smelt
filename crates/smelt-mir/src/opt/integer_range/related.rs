//! Counters that no test bounds, but another counter does.
//!
//! ```text
//! for (let i = 0; i < xs.length; i++) if (keep(xs[i])) xs[n++] = xs[i];
//! ```
//!
//! Nothing compares `n` with anything, so its range alone has no end. But `n`
//! never passes `i`: each turn adds one to `i` and at most one to `n`. That is a
//! difference bound, `n - i <= 0`, and the pass that proves reads in bounds finds
//! those ([`Relations`]). With them `n` is at most what `i` can be.
//!
//! # Why this is no circle
//!
//! The difference bounds are about integers, and that `n` is one is what they
//! should prove. They hold for as long as every local they are about holds an
//! exact integer. At the start of a run each does. If a step ever made one that is
//! not, take the first such step: before it the bounds hold, so the value it makes
//! is one that they allow, and [`settle`] accepts a set of locals only if every
//! such value of each is an integer within 2^53. So there is no first step
//! (`proofs/src/Exact.antt`).

use smelt_hir::TypeInterner;

use super::super::index_bounds::{Assumed, Facts, Relations};
use super::counters::Found;
use super::{
    Analysis, BodyMut, Forms, Hulls, Interval, LocalSet, MAX_LENGTH, Prepared, Value, Values,
    accepted_locals,
};
use crate::{LocalId, Statement};

/// Sets tried before giving up. Each is what the one before it left.
const MAX_ROUNDS: usize = 8;

/// The difference bounds between some integers of a body.
pub(super) struct Related {
    /// The integers they are about.
    pub(super) integers: LocalSet,
    /// The bounds.
    relations: Relations,
    /// The range of all values of a local. A difference can be about one that
    /// nothing reads any more, and of those the states say nothing (`Flow.ever` in
    /// `proofs/src/Flow.antt`).
    ranges: Hulls,
}

/// What is known at a point: the range of each candidate, and how they differ.
pub(super) struct Known {
    /// The ranges, as [`Analysis`] gives them.
    pub(super) values: Values,
    /// The differences, if any run gets here.
    facts: Option<Facts>,
}

impl Known {
    /// What is known on entry to `block`, where the candidates hold `values`.
    pub(super) fn at(block: usize, values: Values, related: Option<&Related>) -> Self {
        Self {
            values,
            facts: related.and_then(|found| found.relations.on_entry(block)),
        }
    }
}

/// What [`settle`] concludes.
pub(super) struct Settled {
    /// The bounds it used.
    pub(super) related: Related,
    /// The range of each local.
    pub(super) hulls: Hulls,
    /// The integer code of each definition.
    pub(super) forms: Forms,
    /// The locals that only hold integers.
    pub(super) accepted: LocalSet,
}

impl Related {
    /// Applies `statement` to `known`.
    pub(super) fn apply(&self, analysis: &Analysis<'_>, statement: &Statement, known: &mut Known) {
        analysis.apply(statement, &mut known.values);
        known.facts = known
            .facts
            .take()
            .and_then(|facts| self.relations.after(statement, facts));
    }

    /// The ranges at `known` of the candidates at `positions`, each narrowed by what
    /// the differences say of it.
    pub(super) fn narrowed(
        &self,
        analysis: &Analysis<'_>,
        known: &Known,
        positions: &[usize],
    ) -> Values {
        let candidates = analysis.candidates;
        let ends_of = |local: LocalId| {
            candidates
                .index
                .get(&local)
                .and_then(|position| known.values.get(*position))
                .map_or((None, None), |value| {
                    let range = if value.whole {
                        value.range
                    } else {
                        let all = self.ranges.get(&local).copied();
                        all.unwrap_or(Interval { lo: None, hi: None })
                    };
                    let bound = |end: Option<i128>| end.and_then(|most| i64::try_from(most).ok());
                    (bound(range.lo.and_then(i128::checked_neg)), bound(range.hi))
                })
        };
        let longest = i64::try_from(MAX_LENGTH).unwrap_or(i64::MAX);
        let facts = known
            .facts
            .clone()
            .and_then(|facts| self.relations.confined(facts, longest, ends_of));
        let narrowed = |position: usize| {
            let value = known.values.get(position)?;
            let Some(local) = candidates
                .locals
                .get(position)
                .filter(|local| self.integers.contains(local))
            else {
                return Some(value);
            };
            let (least, most) = facts
                .as_ref()
                .map_or((None, None), |found| self.relations.ends(found, *local));
            let range = if value.whole {
                value.range
            } else {
                Interval { lo: None, hi: None }
            };
            Some(Value::number(
                range
                    .at_least(least.and_then(|bound| i128::from(bound).checked_neg()))
                    .at_most(most.map(i128::from)),
            ))
        };
        positions
            .iter()
            .map(|position| (*position, narrowed(*position)))
            .collect()
    }
}

/// Whether some element is read or stored at an index that is not `accepted`,
/// and that more could be learned of.
pub(super) fn is_wanted(indexed: &LocalSet, prepared: &Prepared, accepted: &LocalSet) -> bool {
    indexed
        .iter()
        .any(|local| prepared.candidates.contains(*local) && !accepted.contains(local))
}

/// The largest set of candidates it finds that are integers if all of them are.
/// `found` is what the candidates hold without it.
pub(super) fn settle(
    body: &BodyMut<'_>,
    types: &TypeInterner,
    prepared: &Prepared,
    analysis: &Analysis<'_>,
    found: &Found<'_>,
) -> Option<Settled> {
    let mut integers: LocalSet = prepared.candidates.locals.iter().copied().collect();
    for _ in 0..MAX_ROUNDS {
        let relations = Relations::new(
            body.locals,
            body.blocks,
            body.entry,
            types,
            &Assumed {
                shared: &body.shared,
                integers: &integers,
            },
        )?;
        let related = Related {
            integers,
            relations,
            ranges: found.hulls.clone(),
        };
        let (hulls, mut forms) =
            analysis.definition_hulls(found.states, &prepared.definitions, Some(&related));
        let accepted = accepted_locals(
            body.blocks,
            &prepared.definitions,
            &hulls,
            &prepared.quotients,
            &mut forms,
        );
        if related.integers.is_subset(&accepted) {
            return Some(Settled {
                related,
                hulls,
                forms,
                accepted,
            });
        }
        integers = &related.integers & &accepted;
        if integers.is_empty() {
            return None;
        }
    }
    None
}
