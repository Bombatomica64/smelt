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
//! counts at each type the program gives it, and as the erased value: whether the
//! function keeps it as a Rust generic is decided later.
//!
//! So is one that `S` does not declare and `W` has optional: `{ a: number }` seen
//! as `{ a: number; b?: string }` may be given a `b`, and another view of the
//! object may read it at another type.
//!
//! A property whose type is only an absence (`error?: undefined`) is one too, on
//! every record of a program with a value of no static type: an object converted
//! from such a value may hold anything there. There, one that `S` does not declare
//! and `W` has optional is stray-capable without any write.
//!
//! So is a named property of a record with an index signature
//! (`{ [key: string]: number | string; total: number }`): a computed key may name it
//! and is written at the signature's type. One of that very type
//! (`{ [key: string]: number; total: number }`) is only when the program deletes by a
//! key that may name it.
//!
//! So is a property of any record that the program writes through a value of no
//! static type (`(o as any).v = "s"`), by its name or by a computed key, unless what
//! it writes is known to be of the property's type.
//!
//! So is one of a generic class (`Holder<number>`) that the program writes through a
//! wider instantiation (`Holder<unknown>`): [`instance_writes`]. One written through an
//! interface is found as that of any other record.
//!
//! The question is about types only: no value has to be shown to flow from `S`
//! to `W`. Codegen's plan does ask for that flow, so its properties are among
//! these, which a debug assertion there checks. A read this module names and
//! that plan does not costs a `try` one check that never fails.
//!
//! # Which entries
//!
//! Dictionary types can be names of one object ([`crate::record_storage`]). An
//! entry written at one of them may then have no value at another, so every
//! entry of a dictionary is one when the object can hold more than its values.

use std::collections::{HashMap, HashSet};

use smelt_hir::record_views::{may_hold_records_seen, property_widens};
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, RecordMerge, Symbol, Type, TypeArgumentValue, TypeId, TypeInterner};

use crate::int_bools::operand_ty;
use crate::record_storage::{is_named_key, shared_values};
use crate::seen_at::{Act, SeenAt, Written, seen_at};
use crate::type_arguments::substitute_and_intern;
use crate::{
    BasicBlock, BodyOwner, Callee, Constant, GlobalProjection, HirOrigin, LocalId, Mir, MirBody,
    Operand, Place, Rvalue, Statement, Terminator,
};

/// Writes in the instances of generic classes.
mod instance_writes;

pub use instance_writes::{InstanceWrite, instance_writes};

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

    /// Whether this may be the name of the property `name`.
    pub(crate) fn names(self, mir: &Mir, name: Symbol) -> bool {
        match self {
            Self::Field(symbol) => symbol == name,
            Self::Named(text) => {
                mir.names.get(name).or_else(|| mir.symbols.get(name)) == Some(text)
            }
            Self::Computed => true,
        }
    }

    /// The object that `place` is a part of, by its type, and which part. A whole
    /// variable is none.
    pub(crate) fn of_place(
        mir: &Mir,
        body: MirBody<'_>,
        place: &'mir Place,
    ) -> Option<(TypeId, Self)> {
        let (object, key) = match place {
            Place::Local(_) => return None,
            Place::Field { base, field } => (body.local_decl(*base)?.ty, Self::Field(*field)),
            Place::Index { base, index, .. } => (body.local_decl(*base)?.ty, Self::of_index(index)),
            Place::Global { base, projection } => {
                (mir.global(*base)?.ty, projected_key(projection))
            }
        };
        Some((object, key))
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
        let mut wrote = |receiver: TypeId, key| {
            writes.extend(
                receiver_types(&mir.types, receiver)
                    .into_iter()
                    .map(|ty| (ty, key)),
            );
        };
        let of_local = |(base, key)| Some((body.local_decl(base)?.ty, key));
        let mut unnamed = false;
        for block in body.blocks {
            for statement in &block.statements {
                let written = if let Statement::AssignPlace {
                    place: place @ Place::Global { .. },
                    ..
                } = statement
                {
                    PropertyKey::of_place(mir, body, place)
                } else {
                    written_property(statement).and_then(of_local)
                };
                if let Some((receiver, key)) = written {
                    wrote(receiver, key);
                } else {
                    unnamed |= statement.value().is_some_and(writes_unnamed_object);
                }
            }
            // An operation that can throw ends its block.
            if let Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) = &block.terminator
            {
                if let Some((receiver, key)) = changed_property(value).and_then(of_local) {
                    wrote(receiver, key);
                } else {
                    unnamed |= writes_unnamed_object(value);
                }
            }
        }
        if unnamed {
            writes.extend(dictionaries(&mir.types).map(|ty| (ty, PropertyKey::Computed)));
        }
    }
    writes
}

/// What a key the program computes can do to the named properties of a record with an
/// index signature.
#[derive(Debug)]
pub struct OpenKeys<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The keys it may take out of an object.
    removed: Vec<PropertyKey<'mir>>,
    /// What it writes in an object without a static type.
    untyped: HashSet<Written<'mir>>,
}

impl<'mir> OpenKeys<'mir> {
    /// Those of `mir`.
    #[must_use]
    pub fn of(mir: &'mir Mir) -> Self {
        // A dynamic value of Python is no record with an index signature.
        let is_python = |ty: TypeId| mir.types.get(ty) == Some(&Type::PyValue);
        Self {
            mir,
            removed: removed_keys(mir),
            untyped: seen_at(mir)
                .into_iter()
                .filter_map(|seen| match seen.act {
                    Act::Write(written) if !seen.ty.is_some_and(is_python) => Some(written),
                    Act::Write(_) | Act::Read | Act::Pass => None,
                })
                .collect(),
        }
    }

    /// Whether the property `name` of type `ty`, of a record whose signature holds
    /// values of type `value`, can end without a value of its type: a key the program
    /// computes gives it one that it does not have, or takes it out. Only a type that is the signature's,
    /// or that with an absence, is known to hold every value.
    #[must_use]
    pub fn leave_stray(&self, name: Symbol, ty: TypeId, value: TypeId) -> bool {
        !self.hold(ty, value) || self.remove(name)
    }

    /// What such a key can leave under the property `name` of type `ty`, when that is
    /// more than its type.
    fn left(&self, name: Symbol, ty: TypeId, wide: &Left) -> impl Iterator<Item = TypeId> {
        let written = (!self.hold(ty, wide.value)).then_some(wide.value);
        let gone = self.remove(name).then_some(wide.gone);
        written.into_iter().chain(gone)
    }

    /// Whether the program may give the property `name` a value that is not known to be
    /// of type `ty` through an object without a static type.
    #[must_use]
    pub fn write_untyped(&self, name: Symbol, ty: TypeId) -> bool {
        self.mir.types.get(ty) != Some(&Type::Unknown)
            && self.untyped.iter().any(|write| {
                self.names(write.key, name)
                    && !write.value.is_some_and(|value| self.hold(ty, value))
            })
    }

    /// Whether the program writes in an object without a static type at all.
    #[must_use]
    pub fn has_untyped_writes(&self) -> bool {
        !self.untyped.is_empty()
    }

    /// Whether the program may assign the property `name` of an object at all, `writes`
    /// being its [`property_writes`]. A computed key of a dictionary names one of its
    /// entries.
    #[must_use]
    pub fn assign(&self, name: Symbol, writes: &HashSet<(TypeId, PropertyKey<'_>)>) -> bool {
        let is_entry = |receiver: TypeId, key| {
            key == PropertyKey::Computed
                && matches!(
                    self.mir.types.get(receiver),
                    Some(Type::Dict(..) | Type::List(_))
                )
        };
        self.untyped.iter().any(|write| self.names(write.key, name))
            || writes
                .iter()
                .any(|(receiver, key)| !is_entry(*receiver, *key) && self.names(*key, name))
    }

    /// Whether every value of type `value` is known to be one of type `ty`.
    fn hold(&self, ty: TypeId, value: TypeId) -> bool {
        ty == value || peel_optional(&self.mir.types, ty).0 == value
    }

    /// Whether the program may take the property `name` out of an object.
    fn remove(&self, name: Symbol) -> bool {
        self.removed.iter().any(|key| self.names(*key, name))
    }

    /// Whether `key` may be the name of the property `name`.
    fn names(&self, key: PropertyKey<'_>, name: Symbol) -> bool {
        key.names(self.mir, name)
    }
}

/// The types of what a key the program computes can leave under a property.
#[derive(Debug, Clone, Copy)]
struct Left {
    /// The signature's.
    value: TypeId,
    /// That of a property which is not there.
    gone: TypeId,
}

/// What `body` writes in an object without a static type.
pub(crate) fn untyped_writes<'mir>(mir: &'mir Mir, body: MirBody<'mir>) -> Vec<SeenAt<'mir>> {
    let mut writes = Vec::new();
    let is_untyped = |ty: &TypeId| mir.types.get(*ty) == Some(&Type::Unknown);
    let single_use = body.view().single_use_temps();
    for block in body.blocks {
        let called =
            called_operation(block).and_then(|value| Some((changed_property(value)?, Some(value))));
        let stated = block.statements.iter().filter_map(|statement| {
            written_property(statement).map(|written| (written, statement.value()))
        });
        for ((base, key), value) in stated.chain(called) {
            let declared = body.local_decl(base).map(|decl| decl.ty);
            let arms = declared.map(|ty| receiver_types(&mir.types, ty));
            let ty = arms.and_then(|all| all.into_iter().find(is_untyped));
            if declared.is_some() && ty.is_none() {
                continue;
            }
            let written = match value {
                Some(Rvalue::DictAssign { sources, .. }) => sources
                    .iter()
                    .flat_map(|source| copied_entries(mir, body, source, &single_use))
                    .collect(),
                Some(Rvalue::Use(operand)) => vec![Written {
                    key,
                    value: known_type(mir, body, operand),
                }],
                Some(_) | None => vec![Written { key, value: None }],
            };
            writes.extend(written.into_iter().map(|one| SeenAt {
                slot: Some((body.owner, base)),
                ty,
                act: Act::Write(one),
            }));
        }
    }
    writes
}

/// The operation that ends `block`, for one that can throw.
fn called_operation(block: &BasicBlock) -> Option<&Rvalue> {
    let Some(Terminator::Call {
        callee: Callee::Op(value, _),
        ..
    }) = &block.terminator
    else {
        return None;
    };
    Some(value)
}

/// What `Object.assign` writes from `source`. An object literal that nothing else
/// holds has the entries it states and no more; any other source may have entries under
/// every key, whose type only a dictionary says.
fn copied_entries<'mir>(
    mir: &'mir Mir,
    body: MirBody<'mir>,
    source: &Operand,
    single_use: &HashSet<LocalId>,
) -> Vec<Written<'mir>> {
    if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = source
        && single_use.contains(local)
        && let Some(entries) = literal_entries(body, *local)
    {
        return entries
            .iter()
            .map(|(name, value)| Written {
                key: PropertyKey::of_index(name),
                value: known_type(mir, body, value),
            })
            .collect();
    }
    let held = operand_ty(mir, body, source).and_then(|ty| mir.types.get(ty));
    let value = match held {
        Some(Type::Dict(_, value)) => Some(*value),
        Some(_) | None => None,
    };
    vec![Written {
        key: PropertyKey::Computed,
        value,
    }]
}

/// The type of `operand` in `body`, a constant's included.
fn known_type(mir: &Mir, body: MirBody<'_>, operand: &Operand) -> Option<TypeId> {
    let Operand::Const(constant) = operand else {
        return operand_ty(mir, body, operand);
    };
    let language = match body.owner {
        BodyOwner::Function(id) => mir.function(id)?.language,
        BodyOwner::Closure(id) => mir.closure(id)?.language,
    };
    constant.type_in(&mir.types, language)
}

/// The key and the value of one entry of an object literal.
type LiteralEntry = (Operand, Operand);

/// The entries of the object literal that `body` puts in `local`, if it puts one there.
fn literal_entries(body: MirBody<'_>, local: LocalId) -> Option<&[LiteralEntry]> {
    let mut statements = body.blocks.iter().flat_map(|block| &block.statements);
    statements.find_map(|statement| match statement {
        Statement::Assign {
            dest,
            value: Rvalue::Dict(entries),
            ..
        } if *dest == local => Some(entries.as_slice()),
        Statement::Assign { .. }
        | Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => None,
    })
}

/// The keys `mir` may take out of an object: by `delete`, and by any operation that
/// changes a dictionary in place and is not known to only store.
fn removed_keys(mir: &Mir) -> Vec<PropertyKey<'_>> {
    let mut removed = Vec::new();
    for body in mir.bodies() {
        for block in body.blocks {
            for value in block
                .statements
                .iter()
                .filter_map(Statement::value)
                .chain(called_operation(block))
            {
                if !changes_object(mir, &body, value) || only_stores(value) {
                    continue;
                }
                removed.push(changed_property(value).map_or(PropertyKey::Computed, |(_, key)| key));
            }
        }
    }
    removed
}

/// Whether the operation `value` only gives properties a value.
const fn only_stores(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::DictAssign { .. }
            | Rvalue::DictSet { .. }
            | Rvalue::DictSetDefault { .. }
            | Rvalue::DictUpdate { .. }
            | Rvalue::DictEntryPush { .. }
            | Rvalue::ReflectSet { .. }
    )
}

/// Whether the operation `value` changes the properties of an object in place.
/// One that no local names may be any.
fn changes_object(mir: &Mir, body: &MirBody<'_>, value: &Rvalue) -> bool {
    let changed = match value.mutated_receiver() {
        Some(Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base))) => {
            body.local_decl(*base)
        }
        Some(_) => return true,
        None => return matches!(value, Rvalue::DictRemoveKey { .. }),
    };
    changed.is_none_or(|decl| {
        receiver_types(&mir.types, decl.ty)
            .iter()
            .any(|ty| !matches!(mir.types.get(*ty), Some(Type::List(_) | Type::Set(_))))
    })
}

/// Whether the operation `value` changes a dictionary in place that no local
/// names, so that nothing here says of which type.
const fn writes_unnamed_object(value: &Rvalue) -> bool {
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

/// The dictionaries of text keys that can be names of an object with a value
/// theirs do not have. A missing `undefined` is none: the entry then reads as
/// one that is not there.
fn shared_dictionaries(types: &TypeInterner) -> HashSet<TypeId> {
    let lacking = shared_values(types, &|_| true)
        .into_iter()
        .flat_map(|group| {
            let all = group.all;
            group.values.into_iter().filter_map(move |(value, arms)| {
                (arms.null != all.null || arms.arms.len() < all.arms.len()).then_some(value)
            })
        })
        .collect::<HashSet<_>>();
    dictionaries(types)
        .filter(|ty| {
            matches!(types.get(*ty), Some(Type::Dict(key, value))
                if is_named_key(types, *key) && lacking.contains(value))
        })
        .collect()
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
        Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
            changed_property(value)
        }
        Statement::StorageLive(_) => None,
    }
}

/// The object and the property the operation `value` writes or deletes, where a
/// local holds the object.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other operation says itself what it changes"
)]
const fn changed_property(value: &Rvalue) -> Option<(LocalId, PropertyKey<'_>)> {
    match value {
        Rvalue::DictRemoveKey {
            dict: Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base)),
            key,
        } => Some((*base, PropertyKey::of_index(key))),
        // The spread of an object literal fills a new object.
        Rvalue::DictAssign {
            merge: RecordMerge::Literal { .. },
            ..
        } => None,
        Rvalue::DictEntryPush {
            entry:
                Operand::Copy(Place::Index { base, index, .. })
                | Operand::Move(Place::Index { base, index, .. }),
            ..
        } => Some((*base, PropertyKey::of_index(index))),
        // `Object.assign(d, ..)` and every other operation that changes an
        // object in place may write any of its properties.
        _ => match value.mutated_receiver() {
            Some(Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base))) => {
                Some((*base, PropertyKey::Computed))
            }
            _ => None,
        },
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
    /// The names its instances answer by a getter or a method.
    computed: HashSet<Symbol>,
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
    fn shows(
        &self,
        types: &TypeInterner,
        owner: Symbol,
        stored: &[Property],
        computed: Option<&HashSet<Symbol>>,
    ) -> bool {
        matches!(self, Self::Record(name, _) if *name == owner)
            || self.holds(types, stored, computed)
    }

    /// The properties an object with the properties `stored` may be given through
    /// this: those it does not declare and this has optional.
    fn added<'own>(
        &'own self,
        types: &'own TypeInterner,
        stored: &'own [Property],
    ) -> impl Iterator<Item = &'own Property> {
        let declared = match self {
            Self::Record(_, properties) => properties.as_slice(),
            Self::Dictionary(_) => &[],
        };
        declared.iter().filter(|own| {
            may_be_missing(types, own.ty) && stored.iter().all(|held| held.symbol != own.symbol)
        })
    }

    /// Whether an object with the properties `stored` can be seen as this: it has
    /// every one this declares, at the same type or a narrower one, but for those
    /// that may be missing. One of `computed` is answered by code, whatever this
    /// declares.
    fn holds(
        &self,
        types: &TypeInterner,
        stored: &[Property],
        computed: Option<&HashSet<Symbol>>,
    ) -> bool {
        let mut bound = HashMap::new();
        match self {
            Self::Record(_, wanted) => {
                !wanted.is_empty()
                    && wanted.iter().all(|own| {
                        let mut shown = |held: TypeId| {
                            fits(types, held, own.ty, &mut bound)
                                || may_hold_records_seen(types, held, own.ty)
                        };
                        stored
                            .iter()
                            .find(|held| held.symbol == own.symbol)
                            .map_or_else(
                                || {
                                    may_be_missing(types, own.ty)
                                        || computed.is_some_and(|names| names.contains(&own.symbol))
                                },
                                |held| shown(held.ty),
                            )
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

/// Whether a property of type `ty` may be missing from an object.
fn may_be_missing(types: &TypeInterner, ty: TypeId) -> bool {
    matches!(types.get(ty), Some(Type::Optional(_, Absence::Undefined)))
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
#[must_use]
pub fn mentions_param(types: &TypeInterner, ty: TypeId) -> bool {
    types.get(ty).is_some_and(|found| {
        matches!(found, Type::TypeParam { .. })
            || found.children().any(|child| mentions_param(types, child))
    })
}

/// Whether a value written at type `wide` can be one a property of type `held`
/// does not have.
fn leaves_stray(types: &TypeInterner, held: TypeId, wide: TypeId) -> bool {
    property_widens(types, held, wide)
        // `next: Link` over `next: Cell`: a `Link` that is no `Cell`.
        || may_hold_records_seen(types, held, wide)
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
    /// By record and property, the wider types it is written at.
    stored: WiderTypes<Symbol>,
    /// By class, the names its instances answer by a getter or a method.
    computed: HashMap<Symbol, HashSet<Symbol>>,
    /// The type of each static of the program's classes.
    statics: Vec<(Symbol, TypeId)>,
    /// The dictionaries whose object may hold a value theirs do not have.
    shared: HashSet<TypeId>,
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
            computed: HashMap::new(),
            statics: mir
                .classes
                .iter()
                .flat_map(|class| &class.static_fields)
                .map(|field| (field.name, field.ty))
                .collect(),
            shared: shared_dictionaries(&mir.types),
        };
        let records = records(mir, &mut found.types);
        found.computed = records
            .iter()
            .filter(|(_, record)| !record.computed.is_empty())
            .map(|(name, record)| (*name, record.computed.clone()))
            .collect();
        let stated = stated_views(mir, &mut found.types);
        let writes = property_writes(mir);
        intern_erased(&mut found.types, writes.iter().map(|(through, _)| *through));
        for index in 0..found.types.all().len() {
            if let Ok(id) = u32::try_from(index)
                && let Some(seen) = seen_as(&mut found.types, &records, TypeId(id))
            {
                found.seen.insert(TypeId(id), seen);
            }
        }
        let mut written = WiderTypes::<TypeId>::new();
        for (through, key) in writes {
            for view in found.views_of(through, &stated, &records) {
                found.see_write(&view, key, &records, &mut written);
            }
        }
        // An instance of a generic class is seen as another one of the class alone.
        for write in instance_writes(mir, &mut found.types) {
            written
                .entry((write.held, write.property))
                .or_default()
                .insert(write.wide);
        }
        found.keep_untyped(&mut written);
        let keys = OpenKeys::of(mir);
        found.keep_open(mir, &keys, &mut written);
        let mut wider = found.by_record(written);
        found.keep_written_untyped(&keys, &records, &mut wider);
        found.store(&wider, &records);
        found.store_open(mir, &keys);
        found
    }

    /// Adds to `written` what an object without a static type may hold at any type
    /// once it is read as a record: a property whose type is only an absence, and
    /// one that only another view of the record declares.
    fn keep_untyped(&mut self, written: &mut WiderTypes<TypeId>) {
        // `JSON.parse` answers such an object in a program that names no `unknown`.
        let erased = self.types.intern(Type::Unknown);
        // The views with an optional property, by one that they require: a source
        // without that one is not seen as them. `None` for those that require none.
        let mut views = HashMap::<_, Vec<&Seen>>::new();
        for view in self.seen.values() {
            let Seen::Record(_, wanted) = view else {
                continue;
            };
            let missing = |own: &Property| may_be_missing(&self.types, own.ty);
            if wanted.iter().any(missing) {
                let required = wanted.iter().find(|own| !missing(own));
                views
                    .entry(required.map(|own| own.symbol))
                    .or_default()
                    .push(view);
            }
        }
        for (source, seen) in &self.seen {
            let Seen::Record(owner, stored) = seen else {
                continue;
            };
            let answered = self.computed.get(owner);
            let required = stored
                .iter()
                .map(|held| held.symbol)
                .chain(answered.into_iter().flatten().copied())
                .collect::<HashSet<_>>();
            for view in required
                .into_iter()
                .map(Some)
                .chain([None])
                .filter_map(|symbol| views.get(&symbol))
                .flatten()
            {
                let mut added = view.added(&self.types, stored).peekable();
                if added.peek().is_none() || !view.shows(&self.types, *owner, stored, answered) {
                    continue;
                }
                for own in added {
                    written
                        .entry((*source, own.symbol))
                        .or_default()
                        .insert(erased);
                }
            }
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

    /// Adds to `written` the named properties that a computed key may leave without a
    /// value of their type, of each record with an index signature. Such a key may be
    /// the name of one, and is written at the type the signature states, or deleted.
    fn keep_open(&mut self, mir: &Mir, keys: &OpenKeys<'_>, written: &mut WiderTypes<TypeId>) {
        let gone = self.types.intern(Type::UNDEFINED);
        for (source, seen) in &self.seen {
            let Seen::Record(owner, stored) = seen else {
                continue;
            };
            let Some(Type::Dict(_, value)) = mir
                .index_dictionary(*owner)
                .and_then(|index| mir.types.get(index))
            else {
                continue;
            };
            let left = Left {
                value: *value,
                gone,
            };
            for held in stored {
                for wide in keys.left(held.symbol, held.ty, &left) {
                    written
                        .entry((*source, held.symbol))
                        .or_default()
                        .insert(wide);
                }
            }
        }
    }

    /// Adds to `written` the properties that a write in an object without a static type
    /// may leave without a value of their type. Any record may be such an object: codegen
    /// asks which can, and its properties are among these.
    fn keep_written_untyped(
        &mut self,
        keys: &OpenKeys<'_>,
        records: &HashMap<Symbol, Record>,
        written: &mut WiderTypes<Symbol>,
    ) {
        if !keys.has_untyped_writes() {
            return;
        }
        let any = self.types.intern(Type::Unknown);
        for (name, record) in records {
            for held in &record.properties {
                if keys.write_untyped(held.symbol, held.ty) {
                    written.entry((*name, held.symbol)).or_default().insert(any);
                }
            }
        }
    }

    /// Stores what [`Self::keep_open`] finds for the records no value has the type of:
    /// one that only others extend.
    fn store_open(&mut self, mir: &Mir, keys: &OpenKeys<'_>) {
        let gone = self.types.intern(Type::UNDEFINED);
        for interface in &mir.interfaces {
            let Some(Type::Dict(_, value)) = mir
                .index_dictionary(interface.name)
                .and_then(|index| mir.types.get(index))
            else {
                continue;
            };
            let left = Left {
                value: *value,
                gone,
            };
            for field in &interface.fields {
                if !field.visibility.is_own_property() {
                    continue;
                }
                for wide in keys.left(field.name, field.ty, &left) {
                    self.stored
                        .entry((interface.name, field.name))
                        .or_default()
                        .insert(wide);
                }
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
            // What a write through a class type reaches is found apart.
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
        let is_class = |record: &Symbol| {
            records
                .get(record)
                .is_some_and(|own| !own.ancestry.is_empty())
        };
        let through_class = matches!(view, Seen::Record(through, _) if is_class(through));
        for (source, seen) in &self.seen {
            let Seen::Record(name, stored) = seen else {
                continue;
            };
            // What is written in an instance of a generic class through another
            // instantiation is found apart (`instance_writes`).
            if through_class
                && is_class(name)
                && records.get(name).is_some_and(|own| !own.params.is_empty())
            {
                continue;
            }
            let mut wider = stored
                .iter()
                .filter(|held| held.is(key))
                .filter_map(|held| Some((held, view.property(held)?)))
                .filter(|(held, wide)| leaves_stray(&self.types, held.ty, *wide))
                .chain(
                    view.added(&self.types, stored)
                        .filter(|own| own.is(key))
                        .map(|own| (own, own.ty)),
                )
                .peekable();
            if wider.peek().is_none()
                || !view.shows(&self.types, *name, stored, self.computed.get(name))
            {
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

    /// `written` by the name of the record.
    fn by_record(&self, written: WiderTypes<TypeId>) -> WiderTypes<Symbol> {
        let mut found = WiderTypes::<Symbol>::new();
        for ((source, property), wide) in written {
            if let Some(Seen::Record(name, _)) = self.seen.get(&source) {
                found.entry((*name, property)).or_default().extend(wide);
            }
        }
        found
    }

    /// Stores `written`. The classes of one hierarchy are types of one object, so what
    /// holds of one holds of all.
    fn store(&mut self, written: &WiderTypes<Symbol>, records: &HashMap<Symbol, Record>) {
        // By class, those that extend it, at any depth, and itself.
        let mut descendants = HashMap::<Symbol, Vec<Symbol>>::new();
        for (name, record) in records {
            for ancestor in &record.ancestry {
                descendants.entry(*ancestor).or_default().push(*name);
            }
        }
        for ((name, property), wide) in written {
            let relatives = records
                .get(name)
                .into_iter()
                .flat_map(|own| &own.ancestry)
                .filter_map(|ancestor| descendants.get(ancestor))
                .flatten()
                .copied();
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
        if (self.is_empty() && self.shared.is_empty())
            || !usize::try_from(receiver.0).is_ok_and(|index| index < self.known)
        {
            return false;
        }
        receiver_types(&self.types, receiver).iter().any(|ty| {
            self.shared.contains(ty)
                || (!self.is_empty()
                    && self
                        .seen
                        .get(ty)
                        .is_some_and(|view| self.view_read_can_throw(view, key)))
        })
    }

    /// Whether writing or deleting the property `key` of a value of type `receiver`
    /// can throw. The value may be a class seen as an object, and a static holds
    /// only values of its own type, so it refuses one that only `receiver` admits.
    #[must_use]
    pub fn write_can_throw(&self, receiver: TypeId, key: PropertyKey<'_>) -> bool {
        !self.statics.is_empty()
            && receiver_types(&self.types, receiver)
                .into_iter()
                .filter_map(|ty| self.seen.get(&ty))
                .any(|view| {
                    let Seen::Record(_, declared) = view else {
                        return false;
                    };
                    declared.iter().filter(|own| own.is(key)).any(|own| {
                        self.statics
                            .iter()
                            .any(|(name, held)| *name == own.symbol && !self.admits(*held, own.ty))
                    })
                })
    }

    /// [`Self::read_can_throw`] for one type the receiver may have.
    fn view_read_can_throw(&self, view: &Seen, key: PropertyKey<'_>) -> bool {
        self.seen.values().any(|seen| {
            let Seen::Record(owner, stored) = seen else {
                return false;
            };
            let throws = stored.iter().filter(|held| held.is(key)).any(|held| {
                let wide = self.stored.get(&(*owner, held.symbol));
                view.property(held).is_some_and(|read| {
                    wide.into_iter()
                        .flatten()
                        .any(|kept| !self.admits(read, *kept))
                })
            });
            // One it does not declare, which another view gave it.
            let added = || {
                view.added(&self.types, stored)
                    .filter(|read| read.is(key))
                    .any(|read| {
                        self.stored
                            .get(&(*owner, read.symbol))
                            .into_iter()
                            .flatten()
                            .any(|kept| !self.admits(read.ty, *kept))
                    })
            };
            (throws || added()) && view.shows(&self.types, *owner, stored, self.computed.get(owner))
        })
    }

    /// Whether every value of type `kept` is one of type `read`.
    fn admits(&self, read: TypeId, kept: TypeId) -> bool {
        read == kept
            || self.types.get(read) == Some(&Type::Unknown)
            || property_widens(&self.types, kept, read)
            || may_be_missing(&self.types, read)
                && only_absence(&self.types, kept) == Some(Absence::Undefined)
    }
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
    record.computed.extend(class.into_iter().flat_map(|own| {
        let methods = own.methods.iter().filter_map(|id| {
            if let HirOrigin::ClassMethod { method, .. } = mir.function(*id)?.origin {
                Some(method)
            } else {
                None
            }
        });
        methods.chain(own.descriptors.iter().map(|found| found.name))
    }));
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

/// Interns in `types` each of `written` that is over a type parameter with the erased
/// value for it: a function whose type parameter is no Rust generic writes in a record of
/// that type, whatever the caller calls its object. Which are is decided later.
fn intern_erased(types: &mut TypeInterner, written: impl Iterator<Item = TypeId>) {
    let params: Vec<Symbol> = types
        .all()
        .iter()
        .filter_map(|ty| {
            let Type::TypeParam { name } = ty else {
                return None;
            };
            Some(*name)
        })
        .collect();
    if params.is_empty() {
        return;
    }
    let erased = types.intern(Type::Unknown);
    let at = params.into_iter().map(|name| (name, erased)).collect();
    for ty in written {
        substitute_and_intern(types, ty, &at);
    }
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
