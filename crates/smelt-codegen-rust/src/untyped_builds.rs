//! The records an object without a static type is read as.
//!
//! ```ts
//! const raw: any = { value: 1, size: 2 };
//! const p: { size: number } = raw;
//! ```
//!
//! `p` is the object of `raw`: it owns `value`, and lists it first. A record
//! struct has no place for either fact, so these records are stored by reference
//! (`crate::classify`), where the cell's open shape keeps both
//! (`smelt-runtime/src/runtime/live_view.rs`). A typed spread or a
//! `structuredClone` of one builds a record that owns the same properties in the
//! same order, so the records they build are among them.
//!
//! What `JSON.parse` builds at a declared type is not here: its decoder keeps what
//! the type does not declare itself (`crate::json_extras`).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the scan is shared by the classification and the settling of a program"
)]

use std::collections::BTreeSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Callee, Mir, Rvalue, Terminator};

/// How far type walks recurse.
const MAX_DEPTH: usize = 16;

/// The records of `mir` built from an object without a static type, sorted by
/// symbol id.
pub(crate) fn records(mir: &Mir) -> Vec<Symbol> {
    let mut slots = BTreeSet::new();
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        if holds_untyped(mir, source, 0) {
            slots.insert(slot.0);
        }
    });
    // `raw as Plain`: an assertion reads the object at its target in place. Inside
    // a `try` it is a terminator.
    let guarded = mir
        .functions
        .iter()
        .flat_map(|function| &function.blocks)
        .chain(mir.closures.iter().flat_map(|closure| &closure.blocks))
        .filter_map(|block| match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) => Some(&**value),
            _ => None,
        });
    slots.extend(
        crate::stdlib::rvalues(mir)
            .chain(guarded)
            .filter_map(|value| {
                let Rvalue::UnknownCast { target, .. } = value else {
                    return None;
                };
                Some(target.0)
            }),
    );
    let slots = slots.into_iter().map(TypeId).collect::<Vec<_>>();
    let mut records = smelt_mir::json_extras::records_built_as(mir, &slots);
    records.retain(|name| {
        mir.interface_named(*name).is_some_and(|interface| {
            !crate::classify::is_callable_shape(mir, interface)
                && !crate::classify::has_accessor_fields(mir, interface)
        })
    });
    records
}

/// Whether a value of type `ty` holds one without a static type: itself, or
/// through a container or a union arm.
fn holds_untyped(mir: &Mir, ty: TypeId, depth: usize) -> bool {
    let holds = |inner: TypeId| holds_untyped(mir, inner, depth.saturating_add(1));
    depth < MAX_DEPTH
        && match mir.types.get(ty) {
            Some(Type::Unknown) => true,
            Some(
                Type::List(item)
                | Type::Set(item)
                | Type::Optional(item, _)
                | Type::Dict(_, item)
                | Type::JsMap(_, item),
            ) => holds(*item),
            Some(Type::Tuple(items) | Type::Union(items)) => items.iter().copied().any(holds),
            _ => false,
        }
}
