//! Interface properties a class instance answers through a getter.
//!
//! # The rule
//!
//! TypeScript accepts a class instance where an interface is expected when the
//! class has every member the interface declares, and a `get size()` accessor
//! is such a member for a `size: number` property (es-toolkit's `memoize`
//! takes a `MemoizeCache` whose `size` a user's cache class answers with a
//! getter):
//!
//! ```ts
//! interface Store { set(k: string, v: number): void; size: number }
//! class MapStore { data = new Map<string, number>(); set(k: string, v: number) { this.data.set(k, v) }
//!                  get size() { return this.data.size } }
//! const s: Store = new MapStore(); s.set("a", 1); s.size   // 1: the getter runs on every read
//! ```
//!
//! An interface is a record (decision A1, `docs/design/decisions-2026-11.md`):
//! a struct of data fields and bound method closures. The class instance
//! converts to it through the structural adapter
//! (`emitter::coercion::record_adapter`), whose method slots call the
//! instance's own methods. A getter-backed property has no field to copy, and
//! a copy of the getter's value at conversion would answer a stale `size`
//! after the first `set`. A hand port stores the getter and calls it on each
//! read, which is what the record already does for an object literal's
//! `get size()` (`crate::accessor_prelude`): the field is stored as a
//! `SmeltAccessor`. This module extends WHICH fields are accessors: a property
//! of an interface record that some class instance flowing into it answers
//! through its getter ([`settle_class_getter_slots`]). The adapter then
//! stores a getter closure over the instance
//! (`FunctionEmitter::class_getter_slot_expr`).
//!
//! That is for an interface value that is a record built from the instance. Most
//! are a view of the instance itself (`crate::structural_views`), whose accessor
//! runs the getter and where the interface keeps its plain field.
//!
//! # Requirements
//!
//! Behavior: a read of the property through the interface value runs the
//! instance's getter at the time of the read, so a change of the instance's
//! state (through the interface's own methods, or through the instance) is
//! read back. Type preservation: the field keeps the interface's declared
//! property type (`SmeltAccessor<f64>` for `size: number`); nothing is erased.
//!
//! Pay for use: only the interface properties some class getter answers change
//! storage; every other program keeps its exact emission.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the getter lookup is shared with the record adapter in the emitter"
)]

use std::borrow::Cow;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirDescriptor};

/// The instance getter of class `class` (its own or a base's) answering
/// property `property`, when no instance data field of the class shadows it.
pub(crate) fn instance_getter(
    mir: &Mir,
    class: Symbol,
    property: Symbol,
) -> Option<&MirDescriptor> {
    declared_getter(mir, class, property).map(|(_, descriptor)| descriptor)
}

/// [`instance_getter`] with the class that declares it.
fn declared_getter(mir: &Mir, class: Symbol, property: Symbol) -> Option<(Symbol, &MirDescriptor)> {
    let found = crate::classes::find_class(mir, class)?;
    let shadowed = crate::classes::effective_class_fields(mir, found)
        .iter()
        .any(|field| field.name == property && field.visibility != smelt_hir::Visibility::Hidden);
    if shadowed {
        return None;
    }
    let mut current = Some(found);
    let mut depth = 0_usize;
    while let Some(level) = current {
        if let Some(descriptor) = level.descriptors.iter().find(|descriptor| {
            descriptor.name == property
                && descriptor.getter.is_some()
                && !descriptor.is_static
                && !descriptor.data_descriptor
        }) {
            return Some((level.name, descriptor));
        }
        depth = depth.saturating_add(1);
        if depth > 64 {
            return None;
        }
        current = level
            .base
            .and_then(|base| crate::classes::find_class(mir, base));
    }
    None
}

/// The class that declares the getter of `property` an instance of `class` has,
/// which JavaScript names when it refuses a write; and, for each subclass whose
/// instances have another one, that subclass and the class that declares it.
pub(crate) fn getter_owners(
    mir: &Mir,
    class: Symbol,
    property: Symbol,
) -> Option<(Symbol, Vec<(Symbol, Symbol)>)> {
    let (owner, _) = declared_getter(mir, class, property)?;
    let others = mir
        .classes
        .iter()
        .filter(|other| other.name != class && mir.class_derives_from(other.name, class))
        .filter_map(|other| Some((other.name, declared_getter(mir, other.name, property)?.0)))
        .filter(|(_, declaring)| *declaring != owner)
        .collect();
    Some((owner, others))
}

/// Every `(class, interface)` pair some value flow converts an instance of
/// the class into: an assignment, an argument, a returned value, a record or
/// list literal's part, through optional layers. A string-keyed dictionary
/// handed to a record (an object literal the frontend built as a map, then
/// adapted field by field) hands its value type to each of the record's
/// fields. `class` is a program class, `interface` a non-class record.
pub(crate) fn for_each_instance_into_interface(mir: &Mir, mut visit: impl FnMut(Symbol, Symbol)) {
    let strip = |mut ty: TypeId| {
        while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
            ty = *inner;
        }
        ty
    };
    let mut pair = |source: TypeId, slot: TypeId| {
        if let (Some(Type::Class { name: class, .. }), Some(Type::Class { name: record, .. })) =
            (mir.types.get(strip(source)), mir.types.get(strip(slot)))
            && class != record
            && mir.has_class(*class)
            && !mir.has_class(*record)
            && mir
                .interfaces
                .iter()
                .any(|interface| interface.name == *record)
        {
            visit(*class, *record);
        }
    };
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        pair(source, slot);
        if let (Some(Type::Dict(_, value)), Some(Type::Class { name: record, .. })) =
            (mir.types.get(strip(source)), mir.types.get(strip(slot)))
            && let Some(interface) = mir
                .interfaces
                .iter()
                .find(|interface| interface.name == *record)
        {
            for field in crate::classes::effective_interface_fields(mir, interface) {
                pair(*value, field.ty);
            }
        }
    });
}

/// The `(interface, property)` pairs to store as accessors: an instance of a class
/// flows into the interface ([`for_each_instance_into_interface`]), the class
/// answers a member the interface declares with an instance getter
/// ([`instance_getter`]), and the interface value is a record built from the
/// instance. A declared method is such a member when the getter returns a function.
///
/// Where the value is a view of the instance (`crate::structural_views`), the view's
/// accessor runs the getter and the interface keeps its plain field. An accessor
/// field takes its record out of the views, and with it the pairs that relied on it,
/// so the pairs are asked again until none is left out.
fn getter_answered_properties(mir: &Mir) -> Vec<(Symbol, Symbol)> {
    let mut answered = answered_by_getters(mir);
    let mut found: Vec<(Symbol, Symbol)> = Vec::new();
    let mut settled = Cow::Borrowed(mir);
    while !answered.is_empty() {
        let views = crate::structural_views::StructuralViews::plan(&settled);
        let (viewed, copied): (Vec<_>, Vec<_>) = answered
            .into_iter()
            .partition(|(class, (record, _))| views.converts(*class, *record));
        if copied.is_empty() {
            break;
        }
        for (_, slot) in copied {
            if !found.contains(&slot) {
                found.push(slot);
                settled.to_mut().accessor_fields.push(slot);
            }
        }
        answered = viewed;
    }
    found
}

/// Each class an instance of which flows into an interface, with a property of that
/// interface its getter answers.
fn answered_by_getters(mir: &Mir) -> Vec<(Symbol, (Symbol, Symbol))> {
    let mut found = Vec::new();
    for_each_instance_into_interface(mir, |class, record| {
        let Some(interface) = mir
            .interfaces
            .iter()
            .find(|interface| interface.name == record)
        else {
            return;
        };
        for field in crate::classes::effective_interface_fields(mir, interface) {
            let pair = (class, (record, field.name));
            if !found.contains(&pair)
                && !mir.accessor_fields.contains(&pair.1)
                && instance_getter(mir, class, field.name).is_some()
            {
                found.push(pair);
            }
        }
    });
    found
}

/// The classes that answer a property of an interface they flow into with a
/// getter and no setter, where the getter a write meets is another in a subclass
/// ([`getter_owners`]).
pub(crate) fn for_each_refusing_hierarchy(mir: &Mir, mut visit: impl FnMut(Symbol)) {
    for_each_instance_into_interface(mir, |class, record| {
        let refuses = crate::classify::record_fields(mir, record)
            .iter()
            .filter(|field| {
                instance_getter(mir, class, field.name)
                    .is_some_and(|descriptor| descriptor.setter.is_none())
            })
            .any(|field| {
                getter_owners(mir, class, field.name).is_some_and(|(_, others)| !others.is_empty())
            });
        if refuses {
            visit(class);
        }
    });
}

/// Store every interface property a class getter answers as an accessor
/// field (module docs). Idempotent.
pub fn settle_class_getter_slots(mir: &mut Mir) {
    let found = getter_answered_properties(mir);
    mir.accessor_fields.extend(found);
}

/// `mir` with its class getter slots settled: borrowed when nothing changes.
pub(crate) fn settled(mir: &Mir) -> Cow<'_, Mir> {
    let found = getter_answered_properties(mir);
    if found.is_empty() {
        return Cow::Borrowed(mir);
    }
    let mut copy = mir.clone();
    copy.accessor_fields.extend(found);
    Cow::Owned(copy)
}
