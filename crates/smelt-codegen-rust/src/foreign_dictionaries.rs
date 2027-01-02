//! Which typed dictionaries of a program may hold an entry their type does not have.
//!
//! ```ts
//! const names: { first: string; last: string } = { first: "Ada", last: "L" };
//! join(names);                      // at a `Record<string, string>`: all are texts
//! const sizes: Record<string, number> = point as any;   // whatever `point` holds
//! (sizes as any).z = "x";           // written through a name without a type
//! ```
//!
//! An entry of another type is there since the object was made, or is written through
//! another name of it. So a dictionary type may hold one where
//!
//! * a record is seen as it that has a property of another type: one it declares, one of
//!   a wider record it is a name of, or one that something writes into it
//!   ([`StrayPlan`]). A property that this dictionary adds is an entry of its type;
//! * an object without a type is seen as it, unless it is new and empty ([`NewObjects`]);
//! * it is seen without its type, and code that has none may write one of its entries
//!   ([`crate::added_properties`]);
//! * the object had another name before, a dictionary with values of another type;
//! * it has another name, a dictionary whose type allows more, and that is written
//!   (`ages` as a `Record<string, number | string>`).
//!
//! A program that only reads the other name (`JSON.stringify(sizes)`) has none.

use std::collections::{HashMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, Symbol, Type, TypeId};
use smelt_mir::stray_properties::receiver_types;
use smelt_mir::{BasicBlock, Mir, Rvalue};

use crate::added_properties::{self, Writers};
use crate::emitter::live_view::{for_each_object_flow, is_property_dictionary, is_untyped_object};
use crate::new_objects::NewObjects;
use crate::stray_storage::StrayPlan;
use crate::structural_views::StructuralViews;

/// The dictionary types that may hold an entry of another type.
#[derive(Clone, Debug, Default)]
pub(crate) struct ForeignDictionaries(HashSet<TypeId>);

impl ForeignDictionaries {
    /// Those of `mir`, whose records are seen as `views` says and hold what `strays` says.
    pub(crate) fn of(mir: &Mir, views: &StructuralViews, strays: &StrayPlan) -> Self {
        let new = NewObjects::of(mir);
        let names = ObjectNames::of(mir, views, &new);
        let mut foreign = names.untyped.clone();
        let written = added_properties::written(mir, Writers::Untyped);
        let may_be_written = written.dictionaries(mir);
        foreign.extend(names.lent.intersection(&may_be_written));
        if names.loses_types {
            foreign.extend(names.cast.iter().copied());
        }
        let mut known = None;
        while known != Some(foreign.len()) {
            known = Some(foreign.len());
            for (one, other) in names.pairs() {
                if let (Name::Dictionary(own), Name::Dictionary(seen)) = (one, other)
                    && (foreign.contains(&own) || foreign.contains(&seen))
                {
                    foreign.extend([own, seen]);
                }
            }
        }
        let values = ObjectValues {
            mir,
            strays,
            cast: &names.cast,
            had: Names::of(names.pairs()),
            all: Names::of(
                names
                    .pairs()
                    .flat_map(|(one, other)| [(one, other), (other, one)]),
            ),
            written: smelt_mir::stray_properties::property_writes(mir)
                .into_iter()
                .map(|(ty, _)| ty)
                .collect(),
            open: crate::prepared::records_with_more(mir, &written),
        };
        let known_as = names.pairs().flat_map(|(one, other)| [one, other]);
        for name in known_as.collect::<HashSet<_>>() {
            if let Name::Dictionary(dictionary) = name
                && !foreign.contains(&dictionary)
                && values.hold_another(dictionary)
            {
                foreign.insert(dictionary);
            }
        }
        Self(foreign)
    }

    /// Whether there is one.
    pub(crate) fn any(&self) -> bool {
        !self.0.is_empty()
    }

    /// Whether `dictionary` is one.
    pub(crate) fn holds(&self, dictionary: TypeId) -> bool {
        self.0.contains(&dictionary)
    }
}

/// The dictionaries `mir` casts a value without a type to. It is one of the objects where
/// that had a type before (`point as unknown as Record<string, number>`); any other object
/// gives a converted copy, which holds what its type says, and a `new` one holds nothing.
fn cast_to(mir: &Mir, new: &NewObjects) -> impl Iterator<Item = TypeId> {
    mir.bodies()
        .flat_map(|body| {
            let values = body.blocks.iter().flat_map(BasicBlock::values);
            values.map(move |value| (body.owner, value))
        })
        .filter_map(|(owner, cast)| match cast {
            Rvalue::UnknownCast { value, target } => (!new.has(owner, value)).then_some(*target),
            _ => None,
        })
        .flat_map(|target| receiver_types(&mir.types, target))
        .filter(|ty| is_property_dictionary(mir, *ty))
}

/// A type that an object is known by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Name {
    /// A record.
    Record(Symbol),
    /// A typed dictionary.
    Dictionary(TypeId),
}

impl Name {
    /// The one that `ty` is.
    fn of(mir: &Mir, ty: TypeId) -> Option<Self> {
        if is_property_dictionary(mir, ty) {
            return Some(Self::Dictionary(ty));
        }
        record_name(mir, ty).map(Self::Record)
    }
}

/// By name, others of the same objects.
struct Names(HashMap<Name, Vec<Name>>);

impl Names {
    /// The second of each of `pairs`, with the first.
    fn of(pairs: impl Iterator<Item = (Name, Name)>) -> Self {
        let mut names: HashMap<Name, Vec<Name>> = HashMap::new();
        for (one, other) in pairs {
            names.entry(other).or_default().push(one);
        }
        Self(names)
    }

    /// `name`, those with it, those with these, and so on.
    fn reached_from(&self, name: Name) -> HashSet<Name> {
        let mut seen = HashSet::from([name]);
        let mut pending = vec![name];
        while let Some(own) = pending.pop() {
            let next = self.0.get(&own).into_iter().flatten().copied();
            pending.extend(next.filter(|other| seen.insert(*other)));
        }
        seen
    }
}

/// The types one object of a program has, as far as a dictionary is among them.
#[derive(Default)]
struct ObjectNames {
    /// The dictionaries an object without a type is seen as.
    untyped: HashSet<TypeId>,
    /// Those seen without their type.
    lent: HashSet<TypeId>,
    /// Those a value without a type is cast to.
    cast: HashSet<TypeId>,
    /// A name of an object, and one that it is seen by from there.
    seen: HashSet<(Name, Name)>,
    /// Whether a record is seen without its type.
    loses_types: bool,
}

impl ObjectNames {
    /// Those of `mir`, without what its `new` objects are seen as at first.
    fn of(mir: &Mir, views: &StructuralViews, new: &NewObjects) -> Self {
        let mut names = Self {
            cast: cast_to(mir, new).collect(),
            ..Self::default()
        };
        let mut pending = Vec::new();
        for_each_object_flow(mir, new, |from, slot| pending.push((from, slot)));
        let mut seen = HashSet::new();
        while let Some((from, slot)) = pending.pop() {
            if from == slot || !seen.insert((from, slot)) {
                continue;
            }
            let slots = receiver_types(&mir.types, slot);
            for one in receiver_types(&mir.types, from) {
                // A value of an arm goes to that arm.
                let is_arm = |slot: &TypeId| {
                    *slot == one
                        || record_name(mir, *slot)
                            .is_some_and(|name| record_name(mir, one) == Some(name))
                };
                if !slots.iter().any(is_arm) {
                    for other in &slots {
                        names.meet(mir, one, *other);
                        pending.extend(parts(mir, one, *other));
                    }
                }
            }
        }
        names.views(views);
        names
    }

    /// Every two names of one object, the one it had first ahead. A dictionary without its
    /// type may be what is cast to another.
    fn pairs(&self) -> impl Iterator<Item = (Name, Name)> {
        let cast = self.lent.iter().flat_map(|own| {
            let others = self.cast.iter().filter(move |seen| *seen != own);
            others.map(|seen| (Name::Dictionary(*own), Name::Dictionary(*seen)))
        });
        self.seen.iter().copied().chain(cast)
    }

    /// Notes the records that `views` lets each record be seen as.
    fn views(&mut self, views: &StructuralViews) {
        let mut pending: Vec<Name> = self
            .seen
            .iter()
            .flat_map(|(one, other)| [*one, *other])
            .collect();
        while let Some(name) = pending.pop() {
            if let Name::Record(wide) = name {
                let own = views
                    .implementors(wide)
                    .iter()
                    .map(|own| Name::Record(*own));
                pending.extend(own.filter(|own| self.seen.insert((*own, name))));
            }
        }
    }

    /// Notes that an object of the type `one` is seen as one of `other`.
    fn meet(&mut self, mir: &Mir, one: TypeId, other: TypeId) {
        match (Name::of(mir, one), Name::of(mir, other)) {
            // A record made of a dictionary is a copy of its entries.
            (Some(Name::Dictionary(_)), Some(Name::Record(_))) => {}
            (Some(first), Some(then)) => {
                self.seen.insert((first, then));
            }
            (None, Some(Name::Dictionary(dictionary))) if is_untyped_object(mir, one) => {
                self.untyped.insert(dictionary);
            }
            (Some(Name::Dictionary(dictionary)), None) if is_untyped_object(mir, other) => {
                self.lent.insert(dictionary);
            }
            (Some(Name::Record(_)), None) if is_untyped_object(mir, other) => {
                self.loses_types = true;
            }
            _ => {}
        }
    }
}

/// The record type `ty` is, by name.
fn record_name(mir: &Mir, ty: TypeId) -> Option<Symbol> {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => Some(*name),
        _ => None,
    }
}

/// What the parts of a value of the type `one` are seen as where it is seen as `other`: a
/// dictionary in a list, in another dictionary or in a property has the same names.
fn parts(mir: &Mir, one: TypeId, other: TypeId) -> Vec<(TypeId, TypeId)> {
    let (Some(own), Some(seen)) = (mir.types.get(one), mir.types.get(other)) else {
        return Vec::new();
    };
    let children = |kind: &Type| kind.children().collect::<Vec<_>>();
    if matches!(seen, Type::Unknown | Type::TypeParam { .. }) {
        let fields = if let Type::Class { name, .. } = own {
            crate::classify::record_fields(mir, *name)
        } else {
            Vec::new()
        };
        return children(own)
            .into_iter()
            .chain(fields.into_iter().map(|field| field.ty))
            .map(|part| (part, other))
            .collect();
    }
    if matches!(own, Type::Unknown | Type::TypeParam { .. }) {
        return children(seen).into_iter().map(|part| (one, part)).collect();
    }
    let (given, wanted) = (children(own), children(seen));
    if std::mem::discriminant(own) != std::mem::discriminant(seen) || given.len() != wanted.len() {
        return Vec::new();
    }
    given.into_iter().zip(wanted).collect()
}

/// What the objects of a program hold.
struct ObjectValues<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The properties that may hold a value of another type.
    strays: &'mir StrayPlan,
    /// By name of an object, those it had before.
    had: Names,
    /// By name of an object, all others.
    all: Names,
    /// The dictionaries a value without a type is cast to.
    cast: &'mir HashSet<TypeId>,
    /// The types an object is written through.
    written: HashSet<TypeId>,
    /// The records whose objects may own properties they do not declare, which no typed
    /// dictionary added.
    open: HashSet<Symbol>,
}

impl ObjectValues<'_> {
    /// Whether an object seen as `dictionary` may own a property that is no entry of it by
    /// its type: it has had it since it had another name, or it is written by one.
    fn hold_another(&self, dictionary: TypeId) -> bool {
        let Some(Type::Dict(_, wanted)) = self.mir.types.get(dictionary) else {
            return false;
        };
        let name = Name::Dictionary(dictionary);
        let all = self.all.reached_from(name);
        // Dictionaries alone keep what they hold in one store, at one type.
        let is_view = |own: &Name| matches!(own, Name::Record(_));
        if !self.cast.contains(&dictionary) && !all.iter().any(is_view) {
            return false;
        }
        let has_another = |own: Name| match own {
            Name::Dictionary(other) => self.adds_another(other, *wanted),
            Name::Record(record) => {
                let holds_stray = |field: Symbol| {
                    self.strays.keeps(record, field) || self.strays.may_be_undeclared(record, field)
                };
                self.open.contains(&record)
                    || crate::classify::record_fields(self.mir, record)
                        .into_iter()
                        .any(|field| holds_stray(field.name) || !self.fits(field.ty, *wanted))
            }
        };
        let is_written_as_another = |own: Name| {
            matches!(own, Name::Dictionary(other)
                if self.written.contains(&other) && self.adds_another(other, *wanted))
        };
        self.had.reached_from(name).into_iter().any(has_another)
            || all.into_iter().any(is_written_as_another)
    }

    /// Whether an entry of `dictionary` may be no value of the type `wanted`.
    fn adds_another(&self, dictionary: TypeId, wanted: TypeId) -> bool {
        matches!(self.mir.types.get(dictionary), Some(Type::Dict(_, entry))
            if !self.fits(*entry, wanted))
    }

    /// Whether every value of the type `own` is one of the type `wanted`, or `undefined`,
    /// which reads as an absent entry.
    fn fits(&self, own: TypeId, wanted: TypeId) -> bool {
        let types = &self.mir.types;
        // The other type says what a parameter stands for.
        let is_parameter = |ty| matches!(types.get(ty), Some(Type::TypeParam { .. }));
        if own == wanted || is_parameter(own) || is_parameter(wanted) {
            return true;
        }
        let (_, _, own_null) = peel_optional(types, own);
        if own_null && !peel_optional(types, wanted).2 {
            return false;
        }
        let slots = receiver_types(types, wanted);
        receiver_types(types, own).into_iter().all(|arm| {
            slots.contains(&arm)
                || match types.get(arm) {
                    Some(Type::None(absence)) => *absence == Absence::Undefined,
                    Some(Type::Variants(_)) => types
                        .lookup(&Type::String)
                        .is_some_and(|text| slots.contains(&text)),
                    Some(Type::Int | Type::FixedInt(_)) => types
                        .lookup(&Type::Float)
                        .is_some_and(|number| slots.contains(&number)),
                    _ => false,
                }
        })
    }
}
