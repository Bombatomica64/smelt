//! Properties that may hold a value their declared type does not have.
//!
//! ```ts
//! interface Num { v: number }
//! interface Wide { v: number | string }
//! function rename(o: Wide): void { o.v = "s"; }
//! const n: Num = { v: 1 }; rename(n);
//! ```
//!
//! `n.v` is then a string, and reading it as the `number` it is declared to be
//! throws a `TypeError` in the generated program (`stray_storage` in codegen
//! says why, and what holds the string). A `try` has to catch that throw, so
//! lowering asks here which reads can meet such a value
//! ([`StrayProperties::read_can_throw`]).
//!
//! # Which properties
//!
//! A property `p` of a record `S` is *stray-capable* when the program writes `p`
//! through another type `W` that an `S` can be seen as ([`Seen::holds`]) and that
//! declares `p` wider than `S` does ([`property_widens`]). A type parameter
//! counts at each type the program gives it.
//!
//! A property whose type is only an absence (`error?: undefined`) is one too, on
//! every record of a program with a value of no static type: an object converted
//! from such a value may hold anything there.
//!
//! And so is a property that `S` does not declare and `W` declares optional:
//!
//! ```ts
//! interface Named { name: string }
//! interface Labeled { name: string; size?: number }
//! const n: Named = JSON.parse(text); const l: Labeled = n; l.size;
//! ```
//!
//! `S` has no field for what a write through `W`, or code without static types,
//! gives the object there. Nor does `S` say what the object already has: it may
//! have been built as a record that declares the property at a type `W` does not
//! ([`StrayProperties::bridged`]).
//!
//! The question is about types only: no value has to be shown to flow from `S`
//! to `W`. Codegen's plan does ask for that flow, so its properties are among
//! these, which a debug assertion there checks. A read this module names and
//! that plan does not costs a `try` one check that never fails.

use std::collections::{HashMap, HashSet};

use smelt_hir::record_views::{may_lack, property_widens};
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, RecordMerge, Symbol, Type, TypeArgumentValue, TypeId, TypeInterner};

use crate::type_arguments::substitute_and_intern;
use crate::{
    Callee, Constant, GlobalProjection, LocalId, Mir, Operand, Place, Rvalue, Statement, Terminator,
};

/// The one value of a type that is only an absence: `undefined`, `null`, or an
/// optional one of them. `None` for every type that has another value.
#[must_use]
pub fn only_absence(types: &TypeInterner, ty: TypeId) -> Option<Absence> {
    match types.get(ty) {
        Some(Type::Optional(inner, _)) => only_absence(types, *inner),
        Some(Type::None(absence)) => Some(*absence),
        _ => None,
    }
}

/// The property a write names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyKey<'mir> {
    /// A field, by its symbol.
    Field(Symbol),
    /// A key written in the source.
    Named(&'mir String),
    /// A key computed at run time, which may name any property.
    Computed,
}

impl<'mir> PropertyKey<'mir> {
    /// The property the index `key` names.
    #[must_use]
    pub const fn of_index(key: &'mir Operand) -> Self {
        if let Operand::Const(Constant::String(text)) = key {
            Self::Named(text)
        } else {
            Self::Computed
        }
    }
}

/// The types an object reached through a value of type `ty` can have: `ty`
/// without its absences, or each arm of a union (an access reaches the arm held).
#[must_use]
pub fn receiver_types(types: &TypeInterner, ty: TypeId) -> Vec<TypeId> {
    let held = peel_optional(types, ty).0;
    match types.get(held) {
        Some(Type::Union(arms)) => arms
            .iter()
            .map(|arm| peel_optional(types, *arm).0)
            .collect(),
        _ => vec![held],
    }
}

/// Every property `mir` writes or deletes, with the type of the object it is
/// written through.
#[must_use]
pub fn property_writes(mir: &Mir) -> HashSet<(TypeId, PropertyKey<'_>)> {
    let mut writes = HashSet::new();
    for body in mir.bodies() {
        for statement in body.blocks.iter().flat_map(|block| &block.statements) {
            let written = match statement {
                Statement::AssignPlace {
                    place: Place::Global { base, projection },
                    ..
                } => usize::try_from(*base)
                    .ok()
                    .and_then(|index| mir.globals.get(index))
                    .map(|global| (global.ty, projected_key(projection))),
                _ => written_property(statement)
                    .and_then(|(base, key)| Some((body.local_decl(base)?.ty, key))),
            };
            if let Some((receiver, key)) = written {
                writes.extend(
                    receiver_types(&mir.types, receiver)
                        .into_iter()
                        .map(|ty| (ty, key)),
                );
            } else if writes_unnamed_object(statement) {
                writes.extend(dictionaries(&mir.types).map(|ty| (ty, PropertyKey::Computed)));
            }
        }
    }
    writes
}

/// Whether `statement` changes a dictionary in place that no local names, so
/// that nothing here says of which type.
const fn writes_unnamed_object(statement: &Statement) -> bool {
    let (Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }) = statement else {
        return false;
    };
    let dictionary = matches!(
        value,
        Rvalue::DictAssign {
            merge: RecordMerge::Assign,
            ..
        } | Rvalue::DictClear { .. }
            | Rvalue::DictPop { .. }
            | Rvalue::DictPopItem { .. }
            | Rvalue::DictRemoveKey { .. }
            | Rvalue::DictSet { .. }
            | Rvalue::DictSetDefault { .. }
            | Rvalue::DictUpdate { .. }
    );
    dictionary
        && matches!(
            value.mutated_receiver(),
            Some(Operand::Copy(place) | Operand::Move(place)) if !matches!(place, Place::Local(_))
        )
}

/// The dictionary types of a program.
fn dictionaries(types: &TypeInterner) -> impl Iterator<Item = TypeId> {
    types
        .all()
        .iter()
        .zip(0_u32..)
        .filter(|(ty, _)| matches!(ty, Type::Dict(..)))
        .map(|(_, index)| TypeId(index))
}

/// The property a write inside a global names.
const fn projected_key(projection: &GlobalProjection) -> PropertyKey<'_> {
    match projection {
        GlobalProjection::Field(field) => PropertyKey::Field(*field),
        GlobalProjection::Index { index, .. } => PropertyKey::of_index(index),
    }
}

/// The object and the property `statement` writes or deletes, where a local
/// holds the object.
const fn written_property(statement: &Statement) -> Option<(LocalId, PropertyKey<'_>)> {
    match statement {
        Statement::AssignPlace {
            place: Place::Field { base, field },
            ..
        } => Some((*base, PropertyKey::Field(*field))),
        Statement::AssignPlace {
            place: Place::Index { base, index, .. },
            ..
        } => Some((*base, PropertyKey::of_index(index))),
        Statement::DictEntryUpdate { base, index, .. } => {
            Some((*base, PropertyKey::of_index(index)))
        }
        Statement::Assign {
            value:
                Rvalue::DictRemoveKey {
                    dict: Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base)),
                    key,
                },
            ..
        } => Some((*base, PropertyKey::of_index(key))),
        // The spread of an object literal fills a new object.
        Statement::Assign {
            value:
                Rvalue::DictAssign {
                    merge: RecordMerge::Literal { .. },
                    ..
                },
            ..
        }
        | Statement::StorageLive(_) => None,
        Statement::Assign {
            value:
                Rvalue::DictEntryPush {
                    entry:
                        Operand::Copy(Place::Index { base, index, .. })
                        | Operand::Move(Place::Index { base, index, .. }),
                    ..
                },
            ..
        } => Some((*base, PropertyKey::of_index(index))),
        // `Object.assign(d, ..)` and every other operation that changes an
        // object in place may write any of its properties.
        Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
            match value.mutated_receiver() {
                Some(Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base))) => {
                    Some((*base, PropertyKey::Computed))
                }
                _ => None,
            }
        }
    }
}

/// One property of a record.
#[derive(Debug, Clone)]
struct Property {
    /// Its symbol.
    symbol: Symbol,
    /// Its name in the source.
    name: String,
    /// Its type.
    ty: TypeId,
}

impl Property {
    /// Whether `key` names it.
    fn is(&self, key: PropertyKey<'_>) -> bool {
        match key {
            PropertyKey::Field(symbol) => symbol == self.symbol,
            PropertyKey::Named(name) => *name == self.name,
            PropertyKey::Computed => true,
        }
    }
}

/// A record declaration: its type parameters and what it and its parents declare.
#[derive(Debug, Default)]
struct Record {
    /// The names of its type parameters.
    params: Vec<Symbol>,
    /// The properties, inherited ones included, in those parameters.
    properties: Vec<Property>,
    /// The classes it extends, at any depth, and itself. Empty for an interface.
    ancestry: HashSet<Symbol>,
}

/// What an object is seen as.
#[derive(Debug, Clone)]
enum Seen {
    /// A record, by name, with its properties at the type arguments seen.
    Record(Symbol, Vec<Property>),
    /// A dictionary with text keys and typed values.
    Dictionary(TypeId),
}

impl Seen {
    /// The type of the property `held` as this declares it.
    fn property(&self, held: &Property) -> Option<TypeId> {
        match self {
            Self::Record(_, properties) => properties
                .iter()
                .find(|own| own.symbol == held.symbol)
                .map(|own| own.ty),
            Self::Dictionary(value) => Some(*value),
        }
    }

    /// Whether an object of the record `owner` with the properties `stored` can
    /// be seen as this: it is this record, at any type arguments, or
    /// [`Self::holds`] says so.
    fn shows(&self, types: &TypeInterner, owner: Symbol, stored: &[Property]) -> bool {
        matches!(self, Self::Record(name, _) if *name == owner) || self.holds(types, stored)
    }

    /// Whether an object with the properties `stored` can be seen as this: it has
    /// every one this declares, at the same type or a narrower one, or lacks one
    /// that this declares optional.
    fn holds(&self, types: &TypeInterner, stored: &[Property]) -> bool {
        self.holds_but(types, stored, false)
    }

    /// [`Self::holds`], for an object that may have come through a third record:
    /// when `bridged`, a property this declares optional may be stored at any type.
    fn holds_but(&self, types: &TypeInterner, stored: &[Property], bridged: bool) -> bool {
        let mut bound = HashMap::new();
        match self {
            Self::Record(_, wanted) => {
                !wanted.is_empty()
                    && wanted.iter().all(|own| {
                        let held = stored.iter().find(|held| held.symbol == own.symbol);
                        held.is_none_or(|held| bridged || fits(types, held.ty, own.ty, &mut bound))
                            && may_lack(types, own.ty)
                            || held.is_some_and(|held| fits(types, held.ty, own.ty, &mut bound))
                    })
            }
            Self::Dictionary(value) => {
                !stored.is_empty()
                    && stored
                        .iter()
                        .all(|held| fits(types, held.ty, *value, &mut bound))
            }
        }
    }
}

/// The properties of `wanted` that an object with the properties `stored` lacks.
fn lacked<'seen>(
    wanted: &'seen Seen,
    stored: &'seen [Property],
) -> impl Iterator<Item = &'seen Property> {
    let declared = match wanted {
        Seen::Record(_, properties) => properties.as_slice(),
        Seen::Dictionary(_) => &[],
    };
    declared
        .iter()
        .filter(|own| stored.iter().all(|held| held.symbol != own.symbol))
}

/// Whether a property stored at `held` can be seen at `wanted`, a type parameter
/// of `wanted` being what `bound` says: the first type it met.
fn fits(
    types: &TypeInterner,
    held: TypeId,
    wanted: TypeId,
    bound: &mut HashMap<Symbol, TypeId>,
) -> bool {
    if held == wanted || property_widens(types, held, wanted) {
        return true;
    }
    match (types.get(held), types.get(wanted)) {
        (_, Some(Type::TypeParam { name })) => *bound.entry(*name).or_insert(held) == held,
        (Some(Type::Optional(stored, own)), Some(Type::Optional(seen, asked))) => {
            own == asked && fits(types, *stored, *seen, bound)
        }
        (_, Some(Type::Optional(seen, _))) => fits(types, held, *seen, bound),
        (_, Some(Type::Union(arms))) => arms.iter().any(|arm| fits(types, held, *arm, bound)),
        (Some(Type::Class { name, .. }), Some(Type::Class { name: seen, .. })) if name != seen => {
            false
        }
        (Some(own), Some(seen)) => {
            mentions_param(types, wanted)
                && std::mem::discriminant(own) == std::mem::discriminant(seen)
                && own.children().count() == seen.children().count()
                && own
                    .children()
                    .zip(seen.children())
                    .all(|(stored, asked)| fits(types, stored, asked, bound))
        }
        (None, _) | (_, None) => false,
    }
}

/// Whether `ty` mentions a type parameter.
fn mentions_param(types: &TypeInterner, ty: TypeId) -> bool {
    types.get(ty).is_some_and(|found| {
        matches!(found, Type::TypeParam { .. })
            || found.children().any(|child| mentions_param(types, child))
    })
}

/// Whether a value written at type `wide` can be one a property of type `held`
/// does not have.
fn leaves_stray(types: &TypeInterner, held: TypeId, wide: TypeId) -> bool {
    property_widens(types, held, wide)
        // `v?: T` over `v: number`: the absence, whatever `T` is.
        || matches!(types.get(wide), Some(Type::Optional(inner, _)) if mentions_param(types, *inner))
            && !matches!(types.get(held), Some(Type::Optional(..) | Type::Unknown))
}

/// By record (its name or its type) and property, the wider types the property is
/// written at.
type WiderTypes<R> = HashMap<(R, Symbol), HashSet<TypeId>>;

/// A record another extends, with the type arguments it is extended at.
type Parent<'mir> = (Symbol, &'mir [TypeId]);

/// The stray-capable properties of a program (see the module docs).
#[derive(Debug)]
pub struct StrayProperties {
    /// The program's types, and those its generic records have at their arguments.
    types: TypeInterner,
    /// How many of them are the program's own.
    known: usize,
    /// What each record type and typed dictionary is seen as.
    seen: HashMap<TypeId, Seen>,
    /// By record and property, the wider types it is written at, or for a
    /// property the record does not declare, those it may be given at.
    stored: WiderTypes<Symbol>,
    /// The records some object without one of their optional properties is seen
    /// as. Such an object says nothing of the property, and so may be one that
    /// was built with it, at any type.
    bridged: HashSet<Symbol>,
}

impl StrayProperties {
    /// Those of `mir`.
    #[must_use]
    pub fn of(mir: &Mir) -> Self {
        let mut found = Self {
            types: mir.types.clone(),
            known: mir.types.all().len(),
            seen: HashMap::new(),
            stored: HashMap::new(),
            bridged: HashSet::new(),
        };
        let records = records(mir, &mut found.types);
        let stated = stated_views(mir, &mut found.types);
        for index in 0..found.types.all().len() {
            if let Ok(id) = u32::try_from(index)
                && let Some(seen) = seen_as(&mut found.types, &records, TypeId(id))
            {
                found.seen.insert(TypeId(id), seen);
            }
        }
        found.bridged = found.bridges();
        let mut written = WiderTypes::<TypeId>::new();
        for (through, key) in property_writes(mir) {
            if matches!(found.types.get(through), Some(Type::TypeParam { .. })) {
                // It may stand for any record.
                for view in found.seen.values() {
                    if matches!(view, Seen::Record(..)) {
                        found.see_write(view, key, &records, &mut written);
                    }
                }
                continue;
            }
            for view in found.views_of(through, &stated, &records) {
                found.see_write(&view, key, &records, &mut written);
            }
        }
        found.keep_absences(&mut written);
        found.keep_undeclared(&mut written);
        found.keep_spread(&spread_records(mir), &mut written);
        found.store(&written, &records);
        found
    }

    /// Adds to `written` the properties whose type is only an absence, when the
    /// program has a value of no static type: an object it is converted from may
    /// hold anything there.
    fn keep_absences(&self, written: &mut WiderTypes<TypeId>) {
        let Some(erased) = self.types.lookup(&Type::Unknown) else {
            return;
        };
        for (source, seen) in &self.seen {
            let Seen::Record(_, stored) = seen else {
                continue;
            };
            for held in stored {
                if only_absence(&self.types, held.ty).is_some() {
                    written
                        .entry((*source, held.symbol))
                        .or_default()
                        .insert(erased);
                }
            }
        }
    }

    /// The records an object without one of their optional properties is seen as.
    fn bridges(&self) -> HashSet<Symbol> {
        let mut found = HashSet::new();
        for view in self.seen.values() {
            let Seen::Record(name, wanted) = view else {
                continue;
            };
            let optional = wanted.iter().any(|own| may_lack(&self.types, own.ty));
            if optional
                && !found.contains(name)
                && self.seen.values().any(|other| {
                    matches!(other, Seen::Record(owner, stored)
                        if owner != name
                            && lacked(view, stored).next().is_some()
                            && view.holds(&self.types, stored))
                })
            {
                found.insert(*name);
            }
        }
        found
    }

    /// Whether an object of the record `owner` with the properties `stored` can be
    /// seen as `view`, straight or through a third record.
    fn shows(&self, view: &Seen, owner: Symbol, stored: &[Property]) -> bool {
        view.shows(&self.types, owner, stored)
            || matches!(view, Seen::Record(name, _) if self.bridged.contains(name))
                && view.holds_but(&self.types, stored, true)
    }

    /// Adds to `written` the properties objects lack in some record they are seen
    /// as, when the program has a value of no static type: code without types may
    /// have given the object anything there.
    fn keep_undeclared(&self, written: &mut WiderTypes<TypeId>) {
        let Some(erased) = self.types.lookup(&Type::Unknown) else {
            return;
        };
        for view in self.seen.values() {
            if matches!(view, Seen::Record(name, _) if self.bridged.contains(name)) {
                self.see_undeclared(view, |_| Some(erased), written);
            }
        }
    }

    /// Adds to `written` the properties the records `built` from a typed spread
    /// lack in some record they are seen as: the spread object may have them, at
    /// any type.
    fn keep_spread(&mut self, built: &HashSet<Symbol>, written: &mut WiderTypes<TypeId>) {
        if built.is_empty() || self.bridged.is_empty() {
            return;
        }
        let any = self.types.intern(Type::Unknown);
        let mut kept = WiderTypes::new();
        for view in self.seen.values() {
            if matches!(view, Seen::Record(name, _) if self.bridged.contains(name)) {
                self.see_undeclared(view, |_| Some(any), &mut kept);
            }
        }
        for ((record, property), types) in kept {
            if matches!(self.seen.get(&record), Some(Seen::Record(name, _)) if built.contains(name))
            {
                written.entry((record, property)).or_default().extend(types);
            }
        }
    }

    /// Adds to `written`, for every record seen as `view`, each property of `view`
    /// it lacks, at the type `given` answers.
    fn see_undeclared(
        &self,
        view: &Seen,
        given: impl Fn(&Property) -> Option<TypeId>,
        written: &mut WiderTypes<TypeId>,
    ) {
        for (source, seen) in &self.seen {
            let Seen::Record(owner, stored) = seen else {
                continue;
            };
            let mut absent = lacked(view, stored)
                .filter_map(|own| Some((own.symbol, given(own)?)))
                .peekable();
            if absent.peek().is_none() || !self.shows(view, *owner, stored) {
                continue;
            }
            for (property, ty) in absent {
                written.entry((*source, property)).or_default().insert(ty);
            }
        }
    }

    /// The types a write through `through` may be a write through: every
    /// instance of its record, or the dictionaries calls hand to its parameter.
    fn views_of(
        &self,
        through: TypeId,
        stated: &HashSet<(TypeId, TypeId)>,
        records: &HashMap<Symbol, Record>,
    ) -> Vec<Seen> {
        match self.seen.get(&through) {
            // A slot of a class type holds only its own instances.
            Some(Seen::Record(name, _))
                if records
                    .get(name)
                    .is_some_and(|record| !record.ancestry.is_empty()) =>
            {
                Vec::new()
            }
            Some(Seen::Record(name, _)) => self
                .seen
                .values()
                .filter(|other| matches!(other, Seen::Record(own, _) if own == name))
                .cloned()
                .collect(),
            Some(Seen::Dictionary(_)) => std::iter::once(through)
                .chain(
                    stated
                        .iter()
                        .filter(|(declared, _)| *declared == through)
                        .map(|(_, at)| *at),
                )
                .filter_map(|at| self.seen.get(&at).cloned())
                .collect(),
            None => Vec::new(),
        }
    }

    /// Adds to `written` the properties a write of `key` through `view` may leave
    /// stray, by the record type that stores them.
    fn see_write(
        &self,
        view: &Seen,
        key: PropertyKey<'_>,
        records: &HashMap<Symbol, Record>,
        written: &mut WiderTypes<TypeId>,
    ) {
        let bridged = matches!(view, Seen::Record(name, _) if self.bridged.contains(name));
        if bridged {
            self.see_undeclared(view, |own| own.is(key).then_some(own.ty), written);
        }
        for (source, seen) in &self.seen {
            let Seen::Record(name, stored) = seen else {
                continue;
            };
            // An instance of a generic class is never seen as another type.
            if records
                .get(name)
                .is_some_and(|own| !own.ancestry.is_empty() && !own.params.is_empty())
            {
                continue;
            }
            let mut wider = stored
                .iter()
                .filter(|held| held.is(key))
                .filter_map(|held| Some((held, view.property(held)?)))
                .filter(|(held, wide)| {
                    leaves_stray(&self.types, held.ty, *wide)
                        || bridged
                            && may_lack(&self.types, *wide)
                            && !fits(&self.types, held.ty, *wide, &mut HashMap::new())
                })
                .peekable();
            if wider.peek().is_none() || !self.shows(view, *name, stored) {
                continue;
            }
            for (held, wide) in wider {
                written
                    .entry((*source, held.symbol))
                    .or_default()
                    .insert(wide);
            }
        }
    }

    /// Stores `written` by record. The classes of one hierarchy are types of one
    /// object, so what holds of one holds of all.
    fn store(&mut self, written: &WiderTypes<TypeId>, records: &HashMap<Symbol, Record>) {
        for ((source, property), wide) in written {
            let Some(Seen::Record(name, _)) = self.seen.get(source) else {
                continue;
            };
            let relatives = records.get(name).into_iter().flat_map(|own| {
                records
                    .iter()
                    .filter(|(_, other)| !own.ancestry.is_disjoint(&other.ancestry))
                    .map(|(relative, _)| *relative)
            });
            for owner in relatives.chain([*name]) {
                self.stored
                    .entry((owner, *property))
                    .or_default()
                    .extend(wide);
            }
        }
    }

    /// Whether the property `property` of the record `owner` is one.
    #[must_use]
    pub fn stores(&self, owner: Symbol, property: Symbol) -> bool {
        self.stored.contains_key(&(owner, property))
    }

    /// Whether the program has none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.stored.is_empty()
    }

    /// Whether reading the property `key` of a value of type `receiver`, one of
    /// the program's own types, can find a value the type read at does not have.
    #[must_use]
    pub fn read_can_throw(&self, receiver: TypeId, key: PropertyKey<'_>) -> bool {
        !self.is_empty()
            && usize::try_from(receiver.0).is_ok_and(|index| index < self.known)
            && receiver_types(&self.types, receiver)
                .into_iter()
                .filter_map(|ty| self.seen.get(&ty))
                .any(|view| self.view_read_can_throw(view, key))
    }

    /// [`Self::read_can_throw`] for one type the receiver may have.
    fn view_read_can_throw(&self, view: &Seen, key: PropertyKey<'_>) -> bool {
        self.seen.values().any(|seen| {
            let Seen::Record(owner, stored) = seen else {
                return false;
            };
            let bridged = matches!(view, Seen::Record(name, _) if self.bridged.contains(name));
            let holds_other = |property: Symbol, read: TypeId| {
                let kept = self.stored.get(&(*owner, property));
                kept.into_iter()
                    .flatten()
                    .any(|kept| !self.admits(read, *kept))
            };
            let throws = stored.iter().filter(|held| held.is(key)).any(|held| {
                view.property(held).is_some_and(|read| {
                    holds_other(held.symbol, read)
                        // The object was built with the property at a type this one
                        // does not have.
                        || bridged
                            && may_lack(&self.types, read)
                            && !fits(&self.types, held.ty, read, &mut HashMap::new())
                })
            }) || bridged
                && lacked(view, stored)
                    .filter(|own| own.is(key))
                    .any(|own| holds_other(own.symbol, own.ty));
            throws && self.shows(view, *owner, stored)
        })
    }

    /// Whether the property `field` of the record `built`, spread from a value of
    /// type `source` that does not declare it, can be of a type `built` does not
    /// have.
    #[must_use]
    pub fn spread_can_throw(&self, source: TypeId, built: TypeId, field: Symbol) -> bool {
        let (Some(view), Some(Seen::Record(_, wanted))) =
            (self.seen.get(&source), self.seen.get(&built))
        else {
            return false;
        };
        let Some(read) = wanted.iter().find(|own| own.symbol == field) else {
            return false;
        };
        !self.bridged.is_empty()
            && self.seen.values().any(|seen| {
                let Seen::Record(owner, stored) = seen else {
                    return false;
                };
                let kept = self.stored.get(&(*owner, field));
                let held = stored.iter().find(|held| held.symbol == field);
                (kept.into_iter().flatten().any(|kept| !self.admits(read.ty, *kept))
                    || held.is_some_and(|held| {
                        !fits(&self.types, held.ty, read.ty, &mut HashMap::new())
                    }))
                    && self.shows(view, *owner, stored)
            })
    }

    /// Whether every value of type `kept` is one of type `read`.
    fn admits(&self, read: TypeId, kept: TypeId) -> bool {
        read == kept
            || self.types.get(read) == Some(&Type::Unknown)
            || property_widens(&self.types, kept, read)
    }
}

/// The records a typed spread of `mir` builds.
fn spread_records(mir: &Mir) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    for body in mir.bodies() {
        for statement in body.blocks.iter().flat_map(|block| &block.statements) {
            let (Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }) =
                statement
            else {
                continue;
            };
            if !matches!(value, Rvalue::RecordSpread { .. }) {
                continue;
            }
            let built = match statement {
                Statement::Assign { dest, .. } => body.local_decl(*dest).map(|decl| decl.ty),
                Statement::AssignPlace { place, .. } => {
                    crate::int_bools::operand_ty(mir, body, &Operand::Copy(place.clone()))
                }
                _ => None,
            };
            if let Some(Type::Class { name, .. }) = built.and_then(|ty| mir.types.get(ty)) {
                found.insert(*name);
            }
        }
    }
    found
}

/// The record declarations of `mir`, their properties' types interned in
/// `types`.
fn records(mir: &Mir, types: &mut TypeInterner) -> HashMap<Symbol, Record> {
    let mut found = HashMap::new();
    let names: Vec<Symbol> = mir
        .interfaces
        .iter()
        .map(|interface| interface.name)
        .chain(mir.classes.iter().map(|class| class.name))
        .collect();
    for name in names {
        let mut record = Record::default();
        add_declared(mir, types, name, &HashMap::new(), &mut record);
        found.insert(name, record);
    }
    found
}

/// Adds to `record` what the declaration `name` and its parents declare, `at`
/// being what `name`'s type parameters are in `record`.
fn add_declared(
    mir: &Mir,
    types: &mut TypeInterner,
    name: Symbol,
    at: &HashMap<Symbol, TypeId>,
    record: &mut Record,
) {
    let class = mir.classes.iter().find(|class| class.name == name);
    let interface = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == name);
    let (fields, params) = match (class, interface) {
        (Some(found), _) => (&found.fields, &found.type_params),
        (None, Some(found)) => (&found.fields, &found.type_params),
        (None, None) => return,
    };
    let outermost = record.ancestry.is_empty() && record.properties.is_empty();
    if class.is_some() && !record.ancestry.insert(name) {
        return;
    }
    if outermost {
        record.params = params.iter().map(|param| param.name).collect();
    }
    for field in fields {
        if record.properties.iter().all(|own| own.symbol != field.name) {
            let spelled = mir
                .names
                .get(field.name)
                .or_else(|| mir.symbols.get(field.name));
            record.properties.push(Property {
                symbol: field.name,
                name: spelled.unwrap_or_default().to_owned(),
                ty: substitute_and_intern(types, field.ty, at),
            });
        }
    }
    let parents: Vec<Parent<'_>> = class.map_or_else(
        || {
            interface
                .into_iter()
                .flat_map(|own| &own.extends)
                .map(|parent| (parent.parent, parent.args.as_slice()))
                .collect()
        },
        |own| {
            own.base
                .map(|base| (base, own.base_args.as_slice()))
                .into_iter()
                .chain(own.extra_bases.iter().map(|base| (*base, &[][..])))
                .collect()
        },
    );
    for (parent, args) in parents {
        let declared = type_params(mir, parent);
        let bound = declared
            .into_iter()
            .zip(args)
            .map(|(param, arg)| (param, substitute_and_intern(types, *arg, at)))
            .collect();
        add_declared(mir, types, parent, &bound, record);
    }
}

/// The names of the type parameters the record `name` declares.
fn type_params(mir: &Mir, name: Symbol) -> Vec<Symbol> {
    let class = mir.classes.iter().find(|class| class.name == name);
    let interface = mir.interfaces.iter().find(|own| own.name == name);
    class
        .map(|own| &own.type_params)
        .or_else(|| interface.map(|own| &own.type_params))
        .into_iter()
        .flatten()
        .map(|param| param.name)
        .collect()
}

/// What an object of type `ty` is seen as, when its properties are typed.
fn seen_as(
    types: &mut TypeInterner,
    records: &HashMap<Symbol, Record>,
    ty: TypeId,
) -> Option<Seen> {
    let held = types.get(ty)?.clone();
    if let Type::Class { name, args } = held {
        let record = records.get(&name)?;
        let at: HashMap<Symbol, TypeId> = record.params.iter().copied().zip(args).collect();
        let properties = record
            .properties
            .iter()
            .map(|own| Property {
                ty: substitute_and_intern(types, own.ty, &at),
                ..own.clone()
            })
            .collect();
        return Some(Seen::Record(name, properties));
    }
    let Type::Dict(key, value) = held else {
        return None;
    };
    (types.get(key) == Some(&Type::String) && types.get(value) != Some(&Type::Unknown))
        .then_some(Seen::Dictionary(value))
}

/// For each parameter of a generic function, its declared type and what each
/// call's own type arguments make of it.
fn stated_views(mir: &Mir, types: &mut TypeInterner) -> HashSet<(TypeId, TypeId)> {
    let mut found = HashSet::new();
    for block in mir.bodies().flat_map(|body| body.blocks) {
        let Some(Terminator::Call {
            callee: Callee::Static(function, stated),
            ..
        }) = &block.terminator
        else {
            continue;
        };
        let Some(target) = mir.function(*function) else {
            continue;
        };
        let at: HashMap<Symbol, TypeId> = target
            .type_params
            .iter()
            .filter_map(|param| match stated.of(param.name) {
                Some(TypeArgumentValue::Resolved(ty)) => Some((param.name, ty)),
                _ => None,
            })
            .collect();
        if at.is_empty() {
            continue;
        }
        for param in &target.params {
            if let Some(decl) = target.locals.get(param.index()) {
                let declared = peel_optional(types, decl.ty).0;
                found.insert((declared, substitute_and_intern(types, declared, &at)));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests;
