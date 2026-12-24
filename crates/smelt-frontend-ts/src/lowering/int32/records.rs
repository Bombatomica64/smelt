//! Which types carry an int32, and whether two of them agree on it.
//!
//! `int32` is a slot type only as the whole type of a variable, field,
//! parameter or result, so a type carries one exactly when it reaches a class
//! or interface with an int32 member. Two different types may name the same
//! object (`const l: Loose = cursor`). An int32 member may be seen as a
//! `number`: the generated code keeps a value that is no int32 beside the
//! record, and a read as an int32 throws for it. A `number` member is never seen
//! as an int32 ([`Extent`]).

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Crate, Function, FunctionOwner, FunctionType, Item, Param, Symbol, Type, TypeId, TypeInterner,
};

use super::int32_slot;

/// A member of a class or interface: what can be stored in it.
#[derive(Debug, Clone)]
pub(super) enum Member {
    /// A field, at its type.
    Field(TypeId),
    /// A method: a call through it stores each argument and its result.
    Method {
        /// Parameter types.
        params: Vec<TypeId>,
        /// Result type.
        result: TypeId,
    },
}

/// The members of every class and interface, inherited ones included.
#[derive(Debug, Default)]
pub(super) struct Records {
    /// Members by the record's name. An own member precedes an inherited one.
    members: HashMap<Symbol, Vec<(Symbol, Member)>>,
    /// What assigning an accessor property stores into, by class and property.
    setters: HashMap<(Symbol, Symbol), TypeId>,
    /// The records that reach an int32 member.
    holding: HashSet<Symbol>,
}

/// Two records that share a member only one of them declares an int32.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Differs {
    /// The record the value has; `None` for one that is no record.
    pub(super) value: Option<Symbol>,
    /// The record it is used as.
    pub(super) slot: Symbol,
    /// The member.
    pub(super) member: Symbol,
}

/// What two records have to agree on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Extent {
    /// The value is seen as the slot's type: it has to have every int32 field
    /// of the slot, and an int32 may be seen as a `number`.
    Seen,
    /// The value's fields are copied into the slot (`Object.assign`), which
    /// keeps the ones the value does not have.
    Copied,
    /// A class and its parent, or two methods: an int32 on both sides or on
    /// neither.
    Declared,
}

impl Extent {
    /// Whether a value of type `value` can become a `slot`.
    fn allows(self, types: &TypeInterner, value: TypeId, slot: TypeId) -> bool {
        let (from, to) = (int32_slot(types, value), int32_slot(types, slot));
        match self {
            Self::Declared => from.is_some() == to.is_some(),
            Self::Seen | Self::Copied => from.is_some() || to.is_none(),
        }
    }
}

impl Records {
    /// Reads the records of `krate`.
    pub(super) fn of(krate: &Crate) -> Self {
        let mut own: HashMap<Symbol, Vec<(Symbol, Member)>> = HashMap::new();
        let mut parents: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        let mut setters = HashMap::new();
        for item in &krate.items {
            match item {
                Item::Class(class) => {
                    let members = own.entry(class.name).or_default();
                    for item_id in &class.methods {
                        if let Some(Item::Function(function)) = krate.items.get(item_id.0 as usize)
                            && let FunctionOwner::ClassMethod { method, .. } = function.owner
                        {
                            members.push((
                                method,
                                Member::Method {
                                    params: written_params(function)
                                        .iter()
                                        .map(|param| param.ty)
                                        .collect(),
                                    result: function.return_ty,
                                },
                            ));
                        }
                    }
                    members.extend(class.abstract_methods.iter().map(signature));
                    members.extend(
                        class
                            .fields
                            .iter()
                            .map(|field| (field.name, Member::of(&krate.types, field.ty))),
                    );
                    for descriptor in &class.descriptors {
                        if let Some(ty) = descriptor.write_ty {
                            setters.insert((class.name, descriptor.name), ty);
                        }
                        members.push((descriptor.name, Member::Field(descriptor.read_ty)));
                    }
                    parents
                        .entry(class.name)
                        .or_default()
                        .extend(class.program_bases());
                }
                Item::Interface(interface) => {
                    let members = own.entry(interface.name).or_default();
                    members.extend(interface.methods.iter().map(signature));
                    members.extend(
                        interface
                            .fields
                            .iter()
                            .map(|field| (field.name, Member::of(&krate.types, field.ty))),
                    );
                    parents
                        .entry(interface.name)
                        .or_default()
                        .extend(interface.extends.iter().map(|parent| parent.parent));
                }
                _ => {}
            }
        }
        let mut records = Self::default();
        for name in own.keys().copied() {
            let mut members = Vec::new();
            let mut pending = vec![name];
            let mut seen = HashSet::new();
            while let Some(record) = pending.pop() {
                if !seen.insert(record) {
                    continue;
                }
                members.extend(own.get(&record).into_iter().flatten().cloned());
                for ((_, property), ty) in setters.iter().filter(|((class, _), _)| *class == record)
                {
                    records.setters.entry((name, *property)).or_insert(*ty);
                }
                pending.extend(parents.get(&record).into_iter().flatten());
            }
            records.members.insert(name, members);
        }
        records.find_holding(&krate.types);
        records
    }

    /// Marks the records that reach an int32 member, to a fixpoint.
    fn find_holding(&mut self, types: &TypeInterner) {
        loop {
            let found: Vec<Symbol> = self
                .members
                .iter()
                .filter(|(name, members)| {
                    !self.holding.contains(*name)
                        && (members.iter().any(|(_, member)| {
                            member
                                .types()
                                .any(|ty| int32_slot(types, ty).is_some() || self.holds(types, ty))
                        }) || self.setters.iter().any(|((class, _), ty)| {
                            class == *name && int32_slot(types, *ty).is_some()
                        }))
                })
                .map(|(name, _)| *name)
                .collect();
            if found.is_empty() {
                return;
            }
            self.holding.extend(found);
        }
    }

    /// Whether a value of type `ty` can reach an int32 member.
    pub(super) fn holds(&self, types: &TypeInterner, ty: TypeId) -> bool {
        types.get(ty).is_some_and(|shape| {
            matches!(shape, Type::Class { name, .. } if self.holding.contains(name))
                || shape.children().any(|child| self.holds(types, child))
        })
    }

    /// The member `name` of `record`.
    pub(super) fn member(&self, record: Symbol, name: Symbol) -> Option<&Member> {
        self.members(record)
            .iter()
            .find(|(member, _)| *member == name)
            .map(|(_, member)| member)
    }

    /// The members of `record`, own ones first.
    pub(super) fn members(&self, record: Symbol) -> &[(Symbol, Member)] {
        self.members.get(&record).map_or(&[], Vec::as_slice)
    }

    /// What assigning the property `name` of `record` stores into, when a
    /// setter takes it.
    pub(super) fn setter(&self, record: Symbol, name: Symbol) -> Option<TypeId> {
        self.setters.get(&(record, name)).copied()
    }

    /// The int32 fields a `record` declares.
    pub(super) fn int32_fields(&self, types: &TypeInterner, record: Symbol) -> Vec<Symbol> {
        self.members(record)
            .iter()
            .filter(|(_, member)| {
                matches!(member, Member::Field(ty) if int32_slot(types, *ty) == Some(false))
            })
            .map(|(name, _)| *name)
            .collect()
    }

    /// Checks that a value of type `value` can be used as a `slot`.
    pub(super) fn agree(
        &self,
        types: &TypeInterner,
        value: TypeId,
        slot: TypeId,
        extent: Extent,
    ) -> Result<(), Differs> {
        self.agree_within(types, value, slot, extent, &mut HashSet::new())
    }

    /// Worker of [`Self::agree`]; `seen` holds the pairs being compared.
    fn agree_within(
        &self,
        types: &TypeInterner,
        value: TypeId,
        slot: TypeId,
        extent: Extent,
        seen: &mut HashSet<(TypeId, TypeId, Extent)>,
    ) -> Result<(), Differs> {
        if value == slot
            || !(self.holds(types, value) || self.holds(types, slot))
            || !seen.insert((value, slot, extent))
        {
            return Ok(());
        }
        let (Some(from), Some(to)) = (types.get(value), types.get(slot)) else {
            return Ok(());
        };
        match (from, to) {
            // Absence stores no number. An erased slot is a view the reads of
            // which are checked; a type parameter stands for the value's type.
            (Type::None(_) | Type::Never | Type::TypeParam { .. }, _)
            | (_, Type::Unknown | Type::Never | Type::TypeParam { .. } | Type::None(_)) => Ok(()),
            (Type::Optional(inner, _), _) => self.agree_within(types, *inner, slot, extent, seen),
            (_, Type::Optional(inner, _)) => self.agree_within(types, value, *inner, extent, seen),
            (Type::Union(arms), _) => arms
                .iter()
                .try_for_each(|arm| self.agree_within(types, *arm, slot, extent, seen)),
            (_, Type::Union(arms)) => {
                if arms.contains(&value) {
                    return Ok(());
                }
                arms.iter()
                    .filter(|arm| self.may_be(types, value, **arm))
                    .try_for_each(|arm| self.agree_within(types, value, *arm, extent, seen))
            }
            (
                Type::Class {
                    name,
                    args: from_args,
                },
                Type::Class {
                    name: other,
                    args: to_args,
                },
            ) => {
                for (from_arg, to_arg) in from_args.iter().zip(to_args) {
                    self.agree_within(types, *from_arg, *to_arg, extent, seen)?;
                }
                if name == other {
                    return Ok(());
                }
                self.records_agree(types, *name, *other, extent, seen)
            }
            (Type::Function(from), Type::Function(to)) => {
                // It is given what the slot's callers have.
                for (from_param, to_param) in from.params.iter().zip(&to.params) {
                    self.agree_within(types, *to_param, *from_param, Extent::Seen, seen)?;
                }
                self.agree_within(types, from.return_ty, to.return_ty, extent, seen)
            }
            (_, Type::Class { name, .. }) => match self.int32_fields(types, *name).first() {
                Some(member) if !is_scalar(from) => Err(Differs {
                    value: None,
                    slot: *name,
                    member: *member,
                }),
                _ => Ok(()),
            },
            // Containers of different kinds (`[a, b]` as a list): every part of
            // the value goes to a part of the slot it can be.
            _ => {
                let same_kind = std::mem::discriminant(from) == std::mem::discriminant(to)
                    && from.children().count() == to.children().count();
                for (index, part) in from.children().enumerate() {
                    for (other, target) in to.children().enumerate() {
                        if (!same_kind || index == other) && self.may_be(types, part, target) {
                            self.agree_within(types, part, target, extent, seen)?;
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// Whether two records agree on the members they share, as `extent` asks.
    fn records_agree(
        &self,
        types: &TypeInterner,
        value: Symbol,
        slot: Symbol,
        extent: Extent,
        seen: &mut HashSet<(TypeId, TypeId, Extent)>,
    ) -> Result<(), Differs> {
        for (name, target) in self.members(slot) {
            let differs = Differs {
                value: Some(value),
                slot,
                member: *name,
            };
            match (self.member(value, *name), target) {
                (Some(own), _) => self.members_agree(types, own, target, &differs, extent, seen)?,
                (None, Member::Field(ty))
                    if extent == Extent::Seen && int32_slot(types, *ty) == Some(false) =>
                {
                    return Err(differs);
                }
                (None, _) => {}
            }
        }
        Ok(())
    }

    /// Whether two declarations of one member agree; `differs` when not.
    fn members_agree(
        &self,
        types: &TypeInterner,
        value: &Member,
        slot: &Member,
        differs: &Differs,
        extent: Extent,
        seen: &mut HashSet<(TypeId, TypeId, Extent)>,
    ) -> Result<(), Differs> {
        let agreeing = |from: TypeId, to: TypeId, extent: Extent| {
            extent.allows(types, from, to)
                || matches!(types.get(from), Some(Type::TypeParam { .. }))
                || matches!(types.get(to), Some(Type::TypeParam { .. }))
        };
        match (value, slot) {
            (Member::Field(from), Member::Field(to)) => {
                if !agreeing(*from, *to, extent) {
                    return Err(differs.clone());
                }
                self.agree_within(types, *from, *to, Extent::Seen, seen)
            }
            (
                Member::Method { params, result },
                Member::Method {
                    params: given,
                    result: expected,
                },
            ) => {
                // A call has what the slot says: it gives the method the
                // slot's parameters, and takes its result.
                for (from, to) in given
                    .iter()
                    .zip(params)
                    .chain(std::iter::once((result, expected)))
                {
                    if !agreeing(*from, *to, Extent::Declared) {
                        return Err(differs.clone());
                    }
                    self.agree_within(types, *from, *to, Extent::Seen, seen)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Checks a class or interface against a parent it can be used as.
    pub(super) fn overrides_agree(
        &self,
        types: &TypeInterner,
        record: Symbol,
        parent: Symbol,
    ) -> Result<(), Differs> {
        self.records_agree(types, record, parent, Extent::Declared, &mut HashSet::new())
    }

    /// Whether a function value of type `value` can be the method `slot`.
    pub(super) fn function_agrees(
        &self,
        types: &TypeInterner,
        value: &FunctionType,
        slot: &Member,
        differs: &Differs,
    ) -> Result<(), Differs> {
        let value = Member::Method {
            params: value.params.clone(),
            result: value.return_ty,
        };
        self.members_agree(
            types,
            &value,
            slot,
            differs,
            Extent::Seen,
            &mut HashSet::new(),
        )
    }

    /// Whether a value of type `value` could be a `slot`: they are the same
    /// kind of thing, and a record has the int32 fields of the other.
    fn may_be(&self, types: &TypeInterner, value: TypeId, slot: TypeId) -> bool {
        let (Some(from), Some(to)) = (types.get(value), types.get(slot)) else {
            return false;
        };
        match (from, to) {
            (Type::Class { name, .. }, Type::Class { name: other, .. }) => {
                name == other
                    || self.has_int32_fields(types, *name, *other)
                    || self.has_int32_fields(types, *other, *name)
            }
            (Type::Dict(..), Type::Class { name, .. }) => {
                !self.int32_fields(types, *name).is_empty()
            }
            _ => std::mem::discriminant(from) == std::mem::discriminant(to),
        }
    }

    /// Whether a `slot` can hold every value of type `value` as the value it is:
    /// a record with the members of the slot, an int32 or a number as a number.
    /// An erased value can be anything, so only an erased slot holds it. `seen`
    /// holds the pairs being compared.
    pub(super) fn holds_as_is(
        &self,
        types: &TypeInterner,
        slot: TypeId,
        value: TypeId,
        seen: &mut HashSet<(TypeId, TypeId)>,
    ) -> bool {
        if value == slot || !seen.insert((slot, value)) {
            return true;
        }
        let (Some(from), Some(to)) = (types.get(value), types.get(slot)) else {
            return false;
        };
        match (from, to) {
            (Type::Never, _) | (_, Type::Unknown) => true,
            (Type::Union(arms), _) => arms
                .iter()
                .all(|arm| self.holds_as_is(types, slot, *arm, seen)),
            (_, Type::Union(arms)) => arms
                .iter()
                .any(|arm| self.holds_as_is(types, *arm, value, &mut seen.clone())),
            (Type::Optional(inner, absence), Type::Optional(held, other)) => {
                absence == other && self.holds_as_is(types, *held, *inner, seen)
            }
            (Type::None(absence), Type::Optional(held, other)) => {
                absence == other || self.holds_as_is(types, *held, value, seen)
            }
            (_, Type::Optional(held, _)) => self.holds_as_is(types, *held, value, seen),
            (Type::Int | Type::FixedInt(_), Type::Float) => true,
            (
                Type::Class { name, args },
                Type::Class {
                    name: other,
                    args: held,
                },
            ) => {
                if name == other {
                    return args.len() == held.len()
                        && args
                            .iter()
                            .zip(held)
                            .all(|(arg, place)| self.holds_as_is(types, *place, *arg, seen));
                }
                let members = self.members(*other);
                !members.is_empty()
                    && members.iter().all(|(member, place)| {
                        match (self.member(*name, *member), place) {
                            (Some(Member::Field(own)), Member::Field(ty)) => {
                                self.holds_as_is(types, *ty, *own, seen)
                            }
                            (Some(Member::Method { .. }), Member::Method { .. }) => true,
                            (None, Member::Field(ty)) => {
                                matches!(types.get(*ty), Some(Type::Optional(..)))
                            }
                            _ => false,
                        }
                    })
            }
            (
                Type::List(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Tuple(_)
                | Type::Future(_),
                _,
            ) => {
                std::mem::discriminant(from) == std::mem::discriminant(to)
                    && from.children().count() == to.children().count()
                    && from
                        .children()
                        .zip(to.children())
                        .all(|(part, place)| self.holds_as_is(types, place, part, seen))
            }
            _ => false,
        }
    }

    /// Whether `value` declares every int32 field of `slot`, which has one.
    fn has_int32_fields(&self, types: &TypeInterner, value: Symbol, slot: Symbol) -> bool {
        let fields = self.int32_fields(types, slot);
        !fields.is_empty()
            && fields
                .iter()
                .all(|field| self.member(value, *field).is_some())
    }

    /// Checks a part that an operation takes out of a container and puts, as
    /// it is, into a value of type `into`: where that has a place of the part's
    /// own type (`[cursor, loose]` in a list of such pairs), it goes there.
    pub(super) fn agree_as_part(
        &self,
        types: &TypeInterner,
        part: TypeId,
        into: TypeId,
    ) -> Result<(), Differs> {
        let places = parts(types, into);
        parts(types, part)
            .into_iter()
            .filter(|taken| !places.contains(taken))
            .try_for_each(|taken| self.agree_among(types, taken, &places))
    }

    /// Checks a value an operation takes against the other types it involves.
    ///
    /// Nothing states what the operation does with it, so it may land in any
    /// part of `other` it can be: `xs.push(loose)` with `xs: Cursor[]`.
    pub(super) fn agree_with_parts(
        &self,
        types: &TypeInterner,
        value: TypeId,
        other: TypeId,
    ) -> Result<(), Differs> {
        if !(self.holds(types, value) || self.holds(types, other)) {
            return Ok(());
        }
        let places = parts(types, other);
        parts(types, value)
            .into_iter()
            .try_for_each(|part| self.agree_among(types, part, &places))
    }

    /// Checks a value against each of the `places` that it can be.
    fn agree_among(
        &self,
        types: &TypeInterner,
        value: TypeId,
        places: &[TypeId],
    ) -> Result<(), Differs> {
        places
            .iter()
            .filter(|place| {
                matches!(types.get(**place), Some(Type::Class { .. }))
                    && self.may_be(types, value, **place)
            })
            .try_for_each(|place| self.agree(types, value, *place, Extent::Seen))
    }
}

impl Member {
    /// A field's member: a function-typed one is a method.
    fn of(types: &TypeInterner, ty: TypeId) -> Self {
        match types.get(ty) {
            Some(Type::Function(function)) => Self::Method {
                params: function.params.clone(),
                result: function.return_ty,
            },
            _ => Self::Field(ty),
        }
    }

    /// The types it stores.
    fn types(&self) -> impl Iterator<Item = TypeId> {
        let (params, own): (&[TypeId], TypeId) = match self {
            Self::Field(ty) => (&[], *ty),
            Self::Method { params, result } => (params, *result),
        };
        params.iter().copied().chain([own])
    }
}

/// The parameters that a call gives an argument to: a method's first one is the
/// `this` it is called on.
pub(super) fn written_params(function: &Function) -> &[Param] {
    match (&function.owner, function.params.as_slice()) {
        (FunctionOwner::ClassMethod { .. }, [_, written @ ..]) => written,
        (_, params) => params,
    }
}

/// A signature as a member.
fn signature(method: &smelt_hir::MethodSig) -> (Symbol, Member) {
    (
        method.name,
        Member::Method {
            params: method.params.iter().map(|param| param.ty).collect(),
            result: method.return_ty,
        },
    )
}

/// Whether a value of the type has no members a record could take.
pub(super) const fn is_scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
    )
}

/// `ty` and every type inside it, a record's members aside.
pub(super) fn parts(types: &TypeInterner, ty: TypeId) -> Vec<TypeId> {
    let mut found = vec![ty];
    let mut next = 0;
    while let Some(part) = found.get(next).copied() {
        next += 1;
        if let Some(shape) = types.get(part) {
            for child in shape.children() {
                if !found.contains(&child) {
                    found.push(child);
                }
            }
        }
    }
    found
}
