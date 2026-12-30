//! Which variables typed as a union of string literals can be a Rust enum.
//!
//! ```ts
//! type Mode = "fast" | "slow";
//! let mode: Mode = "fast";
//! ```
//!
//! `mode` can be an enum of two when no other text ever gets in. TypeScript's types do
//! not say so: a cast, or a value that was `any`, can bring one. So the program is read
//! as definitions ([`crate::definitions`]), and the texts a variable *holds* are the
//! least sets in which each has those of everything that defines it. A variable is an
//! enum of its union when it holds only texts of it; otherwise it stays a string
//! (`variants_sound` in `proofs/src/Variants.antt`).
//!
//! What a test found to be one of some texts is one of those, whatever the variable that
//! was tested holds.
//!
//! A property of a record is a variable too, one for all objects of the record
//! ([`crate::text_fields`]).
//!
//! # Which union
//!
//! The one its declaration states ([`smelt_hir::literal_texts`]). A variable without an
//! annotation has that of what it is given: `const picked = mode`. Where it is given
//! values of several, it has the one that includes the others, and none when no one
//! does. One that is only given texts written in the program has the union of what it is
//! stored in, and is a string if it goes nowhere.
//!
//! A union is its set of texts: two aliases of one set are one enum.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use smelt_hir::literal_texts::TextUnion;
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Span, TypeId};

mod settle;

pub use settle::settle_literal_variants;

use crate::definitions::{self, Definitions, Follow, Made, Slot, Source};
pub use crate::text_fields::OtherNames;
use crate::text_fields::{Field, TextFields};
use crate::{BodyOwner, FuncId, LocalId, LocalKind, Mir};

/// The texts of a union, sorted.
type Texts<'mir> = &'mir [String];

/// The variables of a program that can be enums.
#[derive(Debug, Default)]
pub struct LiteralVariants<'mir> {
    /// The union of each, by its texts.
    enums: HashMap<Slot, Texts<'mir>>,
    /// The name of each union, for those an alias names.
    names: BTreeMap<Texts<'mir>, &'mir str>,
}

impl<'mir> LiteralVariants<'mir> {
    /// Those of `mir`. A program that declares no literal union is not read.
    #[must_use]
    pub(crate) fn of(mir: &'mir Mir, fields: &'mir TextFields) -> Self {
        if mir.literal_texts.is_empty() {
            return Self::default();
        }
        let names = union_names(mir);
        let definitions = definitions::of_mir(mir, Follow::Whole(fields));
        let declared = declared_unions(mir, fields);
        let held = held_texts(&declared, &definitions);
        let unions = with_given_unions(mir, &declared, &definitions, &held);
        let enums = unions
            .into_iter()
            .filter(|(slot, texts)| holds_only(&held, *slot, texts) && has_own_type(mir, *slot))
            .collect();
        Self {
            enums: agreed(mir, enums),
            names,
        }
    }

    /// The texts of the enum that `local` of the body `owner` can be.
    #[must_use]
    pub fn of_local(&self, owner: BodyOwner, local: LocalId) -> Option<Texts<'mir>> {
        self.enums.get(&Slot::Local(owner, local)).copied()
    }

    /// The texts of the enum that what `function` returns can be.
    #[must_use]
    pub fn of_answer(&self, function: FuncId) -> Option<Texts<'mir>> {
        self.enums.get(&Slot::Answer(function)).copied()
    }

    /// The texts of the enum that the module variable `global` can be.
    #[must_use]
    pub fn of_global(&self, global: u32) -> Option<Texts<'mir>> {
        self.enums.get(&Slot::Global(global)).copied()
    }

    /// The texts of the enum that the property `field` can be.
    #[must_use]
    pub(crate) fn of_field(&self, (record, field): Field) -> Option<Texts<'mir>> {
        self.enums.get(&Slot::Field(record, field)).copied()
    }

    /// The alias that names the union of `texts`: the first by spelling, if several do.
    #[must_use]
    pub fn name(&self, texts: &[String]) -> Option<&'mir str> {
        self.names.get(texts).copied()
    }
}

/// Whether the type of `slot` is written nowhere but there. The result of a method, a
/// generator or an `async` function is also in the type of what it overrides or answers.
fn has_own_type(mir: &Mir, slot: Slot) -> bool {
    let Slot::Answer(function) = slot else {
        return true;
    };
    mir.function(function)
        .is_some_and(|own| definitions::calls_are_direct(own) && !own.is_async)
}

/// `enums` less those whose variable has another name that is of another type: a
/// closure and the body around it have one variable between them.
fn agreed<'mir>(mir: &Mir, mut enums: HashMap<Slot, Texts<'mir>>) -> HashMap<Slot, Texts<'mir>> {
    let names: Vec<_> = definitions::captures(mir).collect();
    loop {
        let before = enums.len();
        for (inside, around) in &names {
            let outside = around.and_then(|slot| enums.get(&slot));
            if outside != enums.get(inside) {
                enums.remove(inside);
                if let Some(slot) = around {
                    enums.remove(slot);
                }
            }
        }
        if enums.len() == before {
            return enums;
        }
    }
}

/// The name of each union that an alias names.
fn union_names(mir: &Mir) -> BTreeMap<Texts<'_>, &str> {
    let mut names = BTreeMap::new();
    let mut open: Vec<_> = mir.literal_texts.iter().map(|(_, noted)| noted).collect();
    open.extend(mir.literal_answers.values());
    while let Some(noted) = open.pop() {
        open.extend(noted.inside.iter().map(|(_, inside)| inside));
        let Some(union) = &noted.own else { continue };
        if let Some(name) = &union.name {
            names
                .entry(union.texts())
                .and_modify(|known: &mut &str| *known = (*known).min(name.as_str()))
                .or_insert(name.as_str());
        }
    }
    names
}

/// Whether `ty` is a string, or that beside an absent value.
fn is_text(mir: &Mir, ty: TypeId) -> bool {
    let held = peel_optional(&mir.types, ty).0;
    mir.types.get(held).is_some_and(smelt_hir::Type::is_text)
}

/// The union each variable is declared with.
fn declared_unions<'mir>(mir: &'mir Mir, fields: &'mir TextFields) -> HashMap<Slot, Texts<'mir>> {
    let noted: HashMap<Span, &TextUnion> = mir
        .literal_texts
        .iter()
        .filter_map(|(span, note)| Some((*span, note.own.as_ref()?)))
        .collect();
    let all_locals = mir.bodies().flat_map(|body| {
        let declared = body.locals.iter().zip(0_u32..);
        declared.map(move |(local, index)| (Slot::Local(body.owner, LocalId(index)), local))
    });
    let locals = all_locals.filter_map(|(slot, local)| {
        let declares = local.kind != LocalKind::Temp && is_text(mir, local.ty);
        let union = noted.get(&local.span).filter(|_| declares)?;
        Some((slot, union.texts()))
    });
    let answers = mir.literal_answers.iter().filter_map(|(function, note)| {
        let texts = note.own.as_ref()?.texts();
        is_text(mir, mir.function(*function)?.return_ty).then_some((Slot::Answer(*function), texts))
    });
    let properties = fields
        .unions()
        .map(|((record, field), union)| (Slot::Field(record, field), union.texts()));
    locals.chain(answers).chain(properties).collect()
}

/// The type of the values of `slot`.
fn slot_type(mir: &Mir, slot: Slot) -> Option<TypeId> {
    match slot {
        Slot::Local(owner, local) => mir.body(owner)?.local_decl(local).map(|decl| decl.ty),
        Slot::Answer(function) => mir.function(function).map(|own| own.return_ty),
        Slot::Global(index) => mir
            .globals
            .get(usize::try_from(index).ok()?)
            .map(|global| global.ty),
        Slot::Field(record, field) => {
            crate::int_bools::declared_field(mir, record, field).map(|own| own.ty)
        }
    }
}

/// What variables have of each other: a set, or any at all.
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

/// The least `found` in which the second variable of each of `pairs` also has what the
/// first has.
fn spread<S: Spread>(
    mut found: HashMap<Slot, S>,
    pairs: impl Iterator<Item = (Slot, Slot)>,
) -> HashMap<Slot, S> {
    let mut takers = HashMap::<Slot, Vec<Slot>>::new();
    for (from, to) in pairs {
        takers.entry(from).or_default().push(to);
    }
    let mut open: Vec<Slot> = found.keys().copied().collect();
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

/// Every known source of every variable.
fn sources<'all, 'mir>(
    definitions: &'all Definitions<'mir>,
) -> impl Iterator<Item = (Slot, Source<'mir>)> + 'all {
    definitions.0.iter().flat_map(|(slot, made)| {
        let known = made.iter().filter_map(|one| match one {
            Made::Of(sources) => Some(sources),
            Made::Anything => None,
        });
        known.flatten().map(|source| (*slot, *source))
    })
}

/// `declared`, with the union of each text variable that declares none: that of its
/// values if it holds only texts of it, else that of the variables it goes to. So the
/// value of `n > 1 ? "fast" : "slow"` has the union of what it is stored in.
fn with_given_unions<'mir>(
    mir: &Mir,
    declared: &HashMap<Slot, Texts<'mir>>,
    definitions: &Definitions<'mir>,
    held: &HashMap<Slot, Held<'mir>>,
) -> HashMap<Slot, Texts<'mir>> {
    let read_by = sources(definitions).filter_map(|(slot, source)| match source {
        Source::Slot(read) | Source::Tested(read) => Some((read, slot)),
        Source::Text(_) | Source::Caller => None,
    });
    let given = read_by.filter(|(_, slot)| !declared.contains_key(slot));
    let mut unions = joined_unions(mir, declared, given);
    unions.retain(|slot, texts| declared.contains_key(slot) || holds_only(held, *slot, texts));
    let taken = copies(definitions).filter(|(read, _)| !unions.contains_key(read));
    joined_unions(mir, &unions, taken.map(|(read, slot)| (slot, read)))
}

/// Each variable whose whole value another is given, with that other one.
fn copies(definitions: &Definitions<'_>) -> impl Iterator<Item = (Slot, Slot)> {
    sources(definitions).filter_map(|(slot, source)| match source {
        Source::Slot(read) => Some((read, slot)),
        Source::Text(_) | Source::Tested(_) | Source::Caller => None,
    })
}

/// `unions` spread along `pairs`. A text variable that gets several has the one that
/// includes the others.
fn joined_unions<'mir>(
    mir: &Mir,
    unions: &HashMap<Slot, Texts<'mir>>,
    pairs: impl Iterator<Item = (Slot, Slot)>,
) -> HashMap<Slot, Texts<'mir>> {
    let own = unions
        .iter()
        .map(|(slot, texts)| (*slot, BTreeSet::from([*texts])));
    let found = spread(own.collect(), pairs);
    let whole = |several: &BTreeSet<Texts<'mir>>| {
        let largest = several.iter().copied().max_by_key(|texts| texts.len())?;
        let includes = |part: &&[String]| part.iter().all(|text| has(largest, text));
        several.iter().all(includes).then_some(largest)
    };
    found
        .into_iter()
        .filter(|(slot, _)| slot_type(mir, *slot).is_some_and(|ty| is_text(mir, ty)))
        .filter_map(|(slot, several)| Some((slot, whole(&several)?)))
        .collect()
}

/// Whether `text` is one of `union`, which is sorted.
fn has(union: &[String], text: &str) -> bool {
    union.binary_search_by(|own| own.as_str().cmp(text)).is_ok()
}

/// The texts a variable holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held<'mir> {
    /// These.
    Texts(BTreeSet<&'mir str>),
    /// Any.
    Any,
}

impl Held<'_> {
    /// Whether they are all in `union`.
    fn is_only(&self, union: &[String]) -> bool {
        match self {
            Self::Texts(texts) => texts.iter().all(|text| has(union, text)),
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

/// Whether every text of `slot` is one of `union`.
fn holds_only(held: &HashMap<Slot, Held<'_>>, slot: Slot, union: Texts<'_>) -> bool {
    held.get(&slot).is_none_or(|own| own.is_only(union))
}

/// The texts each variable holds. A caller outside the program gives a parameter one of
/// the union it is `declared` with, and any text where that is none.
fn held_texts<'mir>(
    declared: &HashMap<Slot, Texts<'mir>>,
    definitions: &Definitions<'mir>,
) -> HashMap<Slot, Held<'mir>> {
    let own = |slot: Slot, made: &Vec<Made<'mir>>| {
        let mut texts = BTreeSet::new();
        for one in made {
            let Made::Of(sources) = one else {
                return Held::Any;
            };
            for source in sources {
                match source {
                    Source::Text(text) => {
                        texts.insert(*text);
                    }
                    Source::Caller => match declared.get(&slot) {
                        Some(union) => texts.extend(union.iter().map(String::as_str)),
                        None => return Held::Any,
                    },
                    Source::Slot(_) | Source::Tested(_) => {}
                }
            }
        }
        Held::Texts(texts)
    };
    let stated = definitions
        .0
        .iter()
        .map(|(slot, made)| (*slot, own(*slot, made)));
    spread(stated.collect(), copies(definitions))
}

#[cfg(test)]
mod tests;
