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
pub(crate) fn instance_getter(mir: &Mir, class: Symbol, property: Symbol) -> Option<&MirDescriptor> {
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
            return Some(descriptor);
        }
        depth = depth.saturating_add(1);
        if depth > 64 {
            return None;
        }
        current = level.base.and_then(|base| crate::classes::find_class(mir, base));
    }
    None
}

/// The `(interface, property)` pairs some class getter answers: a value of a
/// class type flows into a slot of an interface record type (an assignment,
/// an argument, a returned value, a record or list literal's part, through
/// optional layers), and the interface declares a non-callable property the
/// class answers with an instance getter ([`instance_getter`]).
fn getter_answered_properties(mir: &Mir) -> Vec<(Symbol, Symbol)> {
    let strip = |mut ty: TypeId| {
        while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
            ty = *inner;
        }
        ty
    };
    let mut found: Vec<(Symbol, Symbol)> = Vec::new();
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        let (Some(Type::Class { name: class, .. }), Some(Type::Class { name: record, .. })) =
            (mir.types.get(strip(source)), mir.types.get(strip(slot)))
        else {
            return;
        };
        if class == record || !mir.has_class(*class) {
            return;
        }
        let Some(interface) = mir.interfaces.iter().find(|interface| interface.name == *record)
        else {
            return;
        };
        for field in crate::classes::effective_interface_fields(mir, interface) {
            if matches!(mir.types.get(field.ty), Some(Type::Function(_))) {
                continue;
            }
            let pair = (*record, field.name);
            if !found.contains(&pair)
                && !mir.accessor_fields.contains(&pair)
                && instance_getter(mir, *class, field.name).is_some()
            {
                found.push(pair);
            }
        }
    });
    found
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
