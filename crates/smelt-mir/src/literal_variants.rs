//! Which texts typed as a union of string literals can be a Rust enum.
//!
//! ```ts
//! type Mode = "fast" | "slow";
//! const modes: Mode[] = ["fast"];
//! let mode: Mode = modes[0];
//! ```
//!
//! `mode`, and each element of `modes`, can be an enum of two when no other text ever
//! gets in. The types do not say so: a cast, or a value that was `any`, can bring one.
//! So the program is read as definitions ([`crate::definitions`]) of its places
//! ([`crate::places`]), and the texts a place *holds* are the least sets in which each
//! has those of everything that defines it. A place is an enum of its union when it
//! holds only texts of it; otherwise it stays a string (`variants_sound` in
//! `proofs/src/Variants.antt`).
//!
//! What a test found to be one of some texts is one of those, whatever the variable that
//! was tested holds.
//!
//! # Which union
//!
//! The one its declaration states ([`smelt_hir::literal_texts`]): where several places
//! are one, all the texts of theirs. One without a declared union has that of what it is
//! given: `const picked = mode`. Where it is given values of several, it has the one
//! that includes the others, and none when no one does. One that is only given texts
//! written in the program has the union of what it is stored in, and is a string if it
//! goes nowhere.
//!
//! A union is its set of texts: two aliases of one set are one enum.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use smelt_hir::literal_texts::{LiteralTexts, TextUnion};
use smelt_hir::{Type, TypeId, TypeInterner};

mod settle;
/// The types of values where the literal unions are enums.
mod typed;

pub use settle::settle_literal_variants;

use crate::Mir;
use crate::definitions::{Definitions, Follow};
use crate::places::{Graph, PlaceId, Slot};

/// The places of a program that can be enums.
pub(crate) struct LiteralVariants {
    /// The places.
    places: Graph,
    /// The number of the union of each, by the place that stands for it.
    enums: HashMap<PlaceId, u32>,
    /// The unions that are enums.
    pub(crate) unions: Vec<TextUnion>,
}

impl LiteralVariants {
    /// Those of `mir`. None in a program that declares no literal union, which is not
    /// read.
    #[must_use]
    pub(crate) fn of(mir: &Mir) -> Option<Self> {
        if mir.literal_texts.is_empty() {
            return None;
        }
        let definitions = Definitions::of(mir, Follow::Whole);
        let declared = declared_unions(&definitions);
        let held = held_texts(&definitions);
        let texts: HashMap<_, _> = with_given_unions(&declared, &definitions, &held)
            .into_iter()
            .filter(|(place, texts)| holds_only(&held, *place, texts))
            .collect();
        let numbers: BTreeMap<_, u32> = texts
            .values()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .zip(0..)
            .collect();
        let names = union_names(mir);
        let stated = numbers.keys().filter_map(|own| {
            let name = names.get(own.as_slice()).map(|name| (*name).to_owned());
            TextUnion::new(name, own.iter().map(|text| (*text).to_owned()).collect())
        });
        let enums = texts
            .iter()
            .filter_map(|(place, own)| Some((*place, *numbers.get(own)?)))
            .collect();
        Some(Self {
            places: definitions.places.graph,
            enums,
            unions: stated.collect(),
        })
    }

    /// `ty`, the type of `slot`, with an enum for each text that can be one.
    pub(crate) fn retyped(&self, types: &mut TypeInterner, slot: Slot, ty: TypeId) -> TypeId {
        self.places
            .known(slot)
            .map_or(ty, |place| self.typed(types, place, ty))
    }

    /// `ty`, the type of the values in `place`, with an enum for each text that can be
    /// one.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn typed(&self, types: &mut TypeInterner, place: PlaceId, ty: TypeId) -> TypeId {
        // Its texts stay strings ([`crate::places::Places::part`]).
        if types.is_part_of_itself(ty) {
            return ty;
        }
        let Some(kind) = types.get(ty).cloned() else {
            return ty;
        };
        let made = match kind {
            Type::Optional(inner, absence) => {
                Type::Optional(self.typed(types, place, inner), absence)
            }
            Type::String | Type::PyStr => match self.enums.get(&self.places.root(place)) {
                Some(union) => Type::Variants(*union),
                None => return ty,
            },
            _ => {
                let mut positions = 0..;
                let parts = kind.try_map_children(|part| {
                    let own = self.places.known_part(place, positions.next()?);
                    Some(own.map_or(part, |inside| self.typed(types, inside, part)))
                });
                match parts {
                    Some(made) if made != kind => made,
                    _ => return ty,
                }
            }
        };
        types.intern(made)
    }
}

/// What each place of a program holds, to ask of one whether it holds only some texts.
pub(crate) struct NotedPlaces<'mir> {
    /// The places.
    definitions: Definitions<'mir>,
    /// The texts in each.
    held: HashMap<PlaceId, Held<'mir>>,
}

impl<'mir> NotedPlaces<'mir> {
    /// Those of `mir`.
    pub(crate) fn of(mir: &'mir Mir) -> Self {
        let definitions = Definitions::of(mir, Follow::Whole);
        let held = held_texts(&definitions);
        Self { definitions, held }
    }

    /// Whether every text in `slot` is one that `noted` has where the text is.
    pub(crate) fn holds_only(&self, slot: Slot, noted: &LiteralTexts) -> bool {
        let known = self.definitions.places.graph.known(slot);
        known.is_some_and(|place| self.place_holds_only(place, noted))
    }

    /// See [`Self::holds_only`].
    fn place_holds_only(&self, place: PlaceId, noted: &LiteralTexts) -> bool {
        let graph = &self.definitions.places.graph;
        let own = noted.own.as_ref().is_none_or(|union| {
            let texts: Texts<'_> = union.texts().iter().map(String::as_str).collect();
            holds_only(&self.held, graph.root(place), &texts)
        });
        own && noted.inside.iter().all(|(position, part)| {
            let inside = graph.known_part(place, *position);
            inside.is_some_and(|there| self.place_holds_only(there, part))
        })
    }
}

/// The texts of a union.
type Texts<'mir> = Vec<&'mir str>;

/// The texts that the declarations of each place state.
fn declared_unions<'mir>(definitions: &Definitions<'mir>) -> HashMap<PlaceId, Texts<'mir>> {
    let mut found = HashMap::<_, BTreeSet<&str>>::new();
    for (place, union) in &definitions.declared {
        let own = found.entry(definitions.places.root(*place)).or_default();
        own.extend(union.texts().iter().map(String::as_str));
    }
    found
        .into_iter()
        .map(|(place, texts)| (place, texts.into_iter().collect()))
        .collect()
}

/// The name of each union that an alias names.
fn union_names(mir: &Mir) -> BTreeMap<Vec<&str>, &str> {
    let mut names = BTreeMap::new();
    let mut open: Vec<_> = mir.literal_texts.iter().map(|noted| &noted.texts).collect();
    open.extend(mir.literal_answers.values());
    while let Some(noted) = open.pop() {
        open.extend(noted.inside.iter().map(|(_, inside)| inside));
        let Some(union) = &noted.own else { continue };
        if let Some(name) = &union.name {
            names
                .entry(union.texts().iter().map(String::as_str).collect())
                .and_modify(|known: &mut &str| *known = (*known).min(name.as_str()))
                .or_insert(name.as_str());
        }
    }
    names
}

/// What places have of each other: a set, or any at all.
trait Spread: Clone {
    /// Adds `more`, and answers whether that changed anything.
    fn add(&mut self, more: &Self) -> bool;
}

impl<T: Ord + Clone> Spread for BTreeSet<T> {
    fn add(&mut self, more: &Self) -> bool {
        let before = self.len();
        self.extend(more.iter().cloned());
        self.len() != before
    }
}

/// The least `found` in which the second place of each of `pairs` also has what the
/// first has.
fn spread<S: Spread>(
    mut found: HashMap<PlaceId, S>,
    pairs: impl Iterator<Item = (PlaceId, PlaceId)>,
) -> HashMap<PlaceId, S> {
    let mut takers = HashMap::<PlaceId, Vec<PlaceId>>::new();
    for (from, to) in pairs {
        takers.entry(from).or_default().push(to);
    }
    let mut open: Vec<PlaceId> = found.keys().copied().collect();
    while let Some(from) = open.pop() {
        let Some(given) = found.get(&from).cloned() else {
            continue;
        };
        for taker in takers.get(&from).into_iter().flatten() {
            let changed = match found.entry(*taker) {
                Entry::Occupied(mut own) => own.get_mut().add(&given),
                Entry::Vacant(own) => {
                    own.insert(given.clone());
                    true
                }
            };
            if changed {
                open.push(*taker);
            }
        }
    }
    found
}

/// The union of each place: `declared`, or for one that declares none that of its
/// values if it holds only texts of it, else that of the places it goes to. So the value
/// of `n > 1 ? "fast" : "slow"` has the union of what it is stored in.
fn with_given_unions<'mir>(
    declared: &HashMap<PlaceId, Texts<'mir>>,
    definitions: &Definitions<'mir>,
    held: &HashMap<PlaceId, Held<'mir>>,
) -> HashMap<PlaceId, Texts<'mir>> {
    let read = copies(definitions).chain(roots(definitions, &definitions.tested));
    let mut unions = joined_unions(declared, read.filter(|(_, to)| !declared.contains_key(to)));
    unions.retain(|place, texts| declared.contains_key(place) || holds_only(held, *place, texts));
    let taken = copies(definitions).filter(|(from, _)| !unions.contains_key(from));
    joined_unions(&unions, taken.map(|(from, to)| (to, from)))
}

/// Each place whose whole text another is given, with that other one.
fn copies(definitions: &Definitions<'_>) -> impl Iterator<Item = (PlaceId, PlaceId)> {
    roots(definitions, &definitions.places.given)
}

/// `pairs`, by the places that stand for them.
fn roots(
    definitions: &Definitions<'_>,
    pairs: &[(PlaceId, PlaceId)],
) -> impl Iterator<Item = (PlaceId, PlaceId)> {
    let root = |place| definitions.places.root(place);
    pairs.iter().map(move |(from, to)| (root(*from), root(*to)))
}

/// `unions` spread along `pairs`. A place that gets several has the one that includes
/// the others.
fn joined_unions<'mir>(
    unions: &HashMap<PlaceId, Texts<'mir>>,
    pairs: impl Iterator<Item = (PlaceId, PlaceId)>,
) -> HashMap<PlaceId, Texts<'mir>> {
    let own = unions
        .iter()
        .map(|(place, texts)| (*place, BTreeSet::from([texts.clone()])));
    let found = spread(own.collect(), pairs);
    let whole = |several: BTreeSet<Texts<'mir>>| {
        let largest = several.iter().max_by_key(|texts| texts.len())?.clone();
        let includes =
            |part: &Texts<'_>| part.iter().all(|text| largest.binary_search(text).is_ok());
        several.iter().all(includes).then_some(largest)
    };
    found
        .into_iter()
        .filter_map(|(place, several)| Some((place, whole(several)?)))
        .collect()
}

/// The texts a place holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held<'mir> {
    /// These.
    Texts(BTreeSet<&'mir str>),
    /// Any.
    Any,
}

impl Held<'_> {
    /// Whether they are all in `union`, which is sorted.
    fn is_only(&self, union: &[&str]) -> bool {
        match self {
            Self::Texts(texts) => texts.iter().all(|text| union.binary_search(text).is_ok()),
            Self::Any => false,
        }
    }
}

impl Spread for Held<'_> {
    fn add(&mut self, more: &Self) -> bool {
        match (&mut *self, more) {
            (Self::Any, _) => false,
            (Self::Texts(_), Self::Any) => {
                *self = Self::Any;
                true
            }
            (Self::Texts(own), Self::Texts(others)) => own.add(others),
        }
    }
}

/// Whether every text of `place` is one of `union`.
fn holds_only(held: &HashMap<PlaceId, Held<'_>>, place: PlaceId, union: &[&str]) -> bool {
    held.get(&place).is_none_or(|own| own.is_only(union))
}

/// The texts each place holds. Code outside the program puts one of the union a place
/// is declared with there, and any text where that is none.
fn held_texts<'mir>(definitions: &Definitions<'mir>) -> HashMap<PlaceId, Held<'mir>> {
    let places = &definitions.places;
    let mut found = HashMap::<PlaceId, Held<'mir>>::new();
    let mut hold = |place, texts: Held<'mir>| match found.entry(places.root(place)) {
        Entry::Occupied(mut own) => {
            own.get_mut().add(&texts);
        }
        Entry::Vacant(own) => {
            own.insert(texts);
        }
    };
    for (place, text) in &definitions.texts {
        hold(*place, Held::Texts(BTreeSet::from([*text])));
    }
    for (place, union) in &definitions.outside {
        let texts = union.map(|own| own.texts().iter().map(String::as_str).collect());
        hold(*place, texts.map_or(Held::Any, Held::Texts));
    }
    for place in places.open_texts() {
        hold(place, Held::Any);
    }
    spread(found, copies(definitions))
}

#[cfg(test)]
mod tests;
