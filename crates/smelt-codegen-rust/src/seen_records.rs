//! Which record types are seen as which others through their properties.
//!
//! ```ts
//! type A = { v: number; next: A | null };
//! type B = { v: number; next: B | null };
//! const b: B = a;   b.next.v = 7;   a.next.v   // 7
//! ```
//!
//! An `A` is seen as a `B` in place (`crate::structural_views`) only if what its
//! `next` holds is seen as a `B` too: the pair `A -> B` needs itself. A pair of
//! records is therefore not judged alone. Every pair is taken to share, those
//! with a property no view can reach are removed, and so are those that need a
//! removed one, until nothing changes: what is left is the greatest set of pairs
//! in which each has all it needs (`proofs/src/Seen.antt`: the set is one, it
//! contains every other, and the order of the removals does not matter).
//!
//! # What a property needs
//!
//! A property stored at `held` and seen at `wanted` crosses as it is when the two
//! types differ only in the records at the same place ([`Part`]): the types
//! themselves, what an optional holds, or an arm of a union and the arm it enters
//! (`crate::union_arm_fit`). A list or a dictionary of such records is another
//! Rust container, whose conversion is a copy, so it does not cross.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::record_views::property_widens;
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;

use crate::structural_views::{Subclasses, is_viewable_class, is_viewable_shape, matched_fields};
use crate::union_arm_fit::RecordFacts;

/// A record type seen as another one.
pub(crate) type Pair = (Symbol, Symbol);

/// One conversion of a record inside a property that crosses as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    /// A record seen as another shape: a view of its own.
    Seen(Pair),
    /// An instance of a class held as one of an ancestor of the class.
    Upcast(Pair),
    /// A union held as another one: the same arms in another generated enum.
    Rearmed,
}

/// The pairs asked about so far, and the ones that share.
#[derive(Debug, Default)]
pub(crate) struct SeenRecords {
    /// What is known of the arms a value enters.
    facts: RecordFacts,
    /// Each pair that shares, with what its properties need.
    pairs: HashMap<Pair, Vec<Part>>,
    /// Those that do not.
    apart: HashSet<Pair>,
    /// The pairs that need each pair.
    needed_by: HashMap<Pair, Vec<Pair>>,
}

impl SeenRecords {
    /// Judge the pairs of `asked` and every pair they need.
    pub(crate) fn ask(
        &mut self,
        mir: &Mir,
        subclasses: &Subclasses<'_>,
        asked: impl IntoIterator<Item = Pair>,
    ) {
        let mut pending: Vec<Pair> = asked.into_iter().collect();
        let mut failed = Vec::new();
        while let Some(pair) = pending.pop() {
            if self.pairs.contains_key(&pair) || self.apart.contains(&pair) {
                continue;
            }
            let Some(needs) = self.needs(mir, subclasses, pair) else {
                self.apart.insert(pair);
                failed.push(pair);
                continue;
            };
            for need in &needs {
                if let Part::Seen(other) = need {
                    self.needed_by.entry(*other).or_default().push(pair);
                    if self.apart.contains(other) {
                        failed.push(*other);
                    }
                    pending.push(*other);
                }
            }
            self.pairs.insert(pair, needs);
        }
        self.remove(failed);
    }

    /// Take the pairs `refused` out, and those that need one of them. Answers
    /// every pair that no longer shares.
    pub(crate) fn remove(&mut self, refused: impl IntoIterator<Item = Pair>) -> HashSet<Pair> {
        let mut gone = HashSet::new();
        let mut pending: Vec<Pair> = refused.into_iter().collect();
        while let Some(pair) = pending.pop() {
            if gone.insert(pair) {
                self.pairs.remove(&pair);
                self.apart.insert(pair);
                pending.extend(self.needed_by.get(&pair).into_iter().flatten());
            }
        }
        gone
    }

    /// Whether the records of `pair` share.
    pub(crate) fn shares(&self, pair: Pair) -> bool {
        self.pairs.contains_key(&pair)
    }

    /// Whether some pair sees a property as another record type.
    pub(crate) fn has_parts(&self) -> bool {
        self.pairs.values().any(|parts| !parts.is_empty())
    }

    /// The conversions the properties of `pair` need; none when each is lent,
    /// widened or absent.
    pub(crate) fn parts(&self, pair: Pair) -> &[Part] {
        self.pairs.get(&pair).map_or(&[], Vec::as_slice)
    }

    /// Whether a property stored at `held` is seen at `wanted` as it is, by the
    /// conversion of records in it.
    pub(crate) fn sees(&self, mir: &Mir, held: TypeId, wanted: TypeId) -> bool {
        self.crossing(mir, held, wanted).is_some_and(|parts| {
            !parts.is_empty()
                && parts.iter().all(|part| match part {
                    Part::Seen(pair) => self.pairs.contains_key(pair),
                    Part::Upcast(_) | Part::Rearmed => true,
                })
        })
    }

    /// What the properties of `pair` need; `None` when one cannot be reached.
    fn needs(&self, mir: &Mir, subclasses: &Subclasses<'_>, (from, to): Pair) -> Option<Vec<Part>> {
        let instance = matched_fields(mir, from, to)?;
        // The object may be of any class below.
        if !subclasses
            .descendants(from)
            .iter()
            .all(|cell| crate::structural_views::lends_as_base(mir, *cell, from, to))
        {
            return None;
        }
        let mut needs = Vec::new();
        for field in &instance.fields {
            if let Some(held) = field.held {
                needs.extend(self.crossing(mir, held, field.wanted)?);
            }
        }
        Some(needs)
    }

    /// The parts a value of type `held` converts to be one of type `wanted`,
    /// staying the value it is; `None` when it does not stay so.
    pub(crate) fn crossing(&self, mir: &Mir, held: TypeId, wanted: TypeId) -> Option<Vec<Part>> {
        let mut parts = Vec::new();
        self.cross(mir, held, wanted, &mut parts).then_some(parts)
    }

    /// [`Self::crossing`], into `parts`.
    fn cross(&self, mir: &Mir, held: TypeId, wanted: TypeId, parts: &mut Vec<Part>) -> bool {
        if held == wanted || property_widens(&mir.types, held, wanted) {
            return true;
        }
        match (mir.types.get(held), mir.types.get(wanted)) {
            (Some(Type::Optional(stored, own)), Some(Type::Optional(seen, asked))) => {
                own == asked && self.cross(mir, *stored, *seen, parts)
            }
            (Some(Type::Optional(..) | Type::Unknown) | None, _) => false,
            (_, Some(Type::Optional(seen, _))) => self.cross(mir, held, *seen, parts),
            (Some(Type::Class { .. }), Some(Type::Class { .. })) => record_part(mir, held, wanted)
                .is_some_and(|part| {
                    parts.push(part);
                    true
                }),
            (Some(Type::Class { .. } | Type::Union(_)), Some(Type::Union(_))) => {
                let (Some(own), Some(seen)) = (
                    crate::structural_views::stored_arms(mir, &held),
                    crate::structural_views::stored_arms(mir, &wanted),
                ) else {
                    return false;
                };
                parts.push(Part::Rearmed);
                own.iter().filter(|arm| !seen.contains(arm)).all(|arm| {
                    let fits = self.entered(mir, *arm, seen);
                    !fits.is_empty()
                        && fits
                            .into_iter()
                            .all(|entered| self.cross(mir, *arm, entered, parts))
                })
            }
            _ => false,
        }
    }

    /// The arms of `arms` that a record of type `held` enters.
    pub(crate) fn entered(&self, mir: &Mir, held: TypeId, arms: &[TypeId]) -> Vec<TypeId> {
        if arms.contains(&held) {
            return vec![held];
        }
        if !matches!(mir.types.get(held), Some(Type::Class { .. })) {
            return Vec::new();
        }
        crate::union_arm_fit::fitting_arms(mir, &self.facts, held, arms)
            .into_iter()
            .map(|fit| fit.arm)
            .collect()
    }
}

/// The conversion of a record of type `held` to one of the record type `wanted`:
/// one the generated Rust makes over the same cell when the pair shares.
fn record_part(mir: &Mir, held: TypeId, wanted: TypeId) -> Option<Part> {
    let (
        Some(Type::Class {
            name: from,
            args: own,
        }),
        Some(Type::Class {
            name: to,
            args: asked,
        }),
    ) = (mir.types.get(held), mir.types.get(wanted))
    else {
        return None;
    };
    if from == to {
        return None;
    }
    if is_viewable_shape(mir, *to).is_none() {
        // Only a class without type parameters is viewable.
        return (is_viewable_class(mir, *from).is_some()
            && is_viewable_class(mir, *to).is_some()
            && mir.class_derives_from(*from, *to))
        .then_some(Part::Upcast((*from, *to)));
    }
    // A record is one instance of a generic shape, which has to be the one asked.
    let params = crate::structural_views::record_type_params(mir, *from);
    let mut at_own = crate::generic_bindings::CalleeTypeParamBindings::unbound(params.clone());
    for (param, arg) in params.iter().zip(own) {
        at_own.state(*param, *arg);
    }
    let natural = matched_fields(mir, *from, *to)?
        .args
        .into_iter()
        .map(|arg| crate::generic_bindings::substituted_type_id_interning(mir, arg, &at_own))
        .collect::<Option<Vec<_>>>()?;
    (natural == *asked).then_some(Part::Seen((*from, *to)))
}
