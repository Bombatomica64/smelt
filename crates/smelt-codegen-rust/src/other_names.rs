//! The names an object of a record has besides one of that record, for
//! [`smelt_mir::literal_variants`].
//!
//! ```text
//! interface Car { mode: Mode; wheels: Wheel[] }
//! interface Seen { mode: string; wheels: Round[] }
//! const seen: Seen = car;         // a `Car` is a `Seen`, and a `Wheel` a `Round`
//! ```
//!
//! They are read off every value the program hands to a slot
//! (`classify::for_each_value_flow_into_parts`), at each position the types of both have
//! in common. It does not matter here whether the object is viewed there or copied: a
//! copy takes the values of its properties. Where a record meets a type that is none, it
//! counts as reached without a type.

#![expect(
    clippy::redundant_pub_crate,
    reason = "`prepared` asks it for the whole program"
)]

use std::collections::HashSet;
use std::mem::discriminant;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;
use smelt_mir::literal_variants::OtherNames;

use crate::classify::{for_each_value_flow_into_parts, record_field_type, record_fields};

/// The other names of the objects of `mir`.
pub(crate) fn of(mir: &Mir) -> OtherNames {
    let mut found = OtherNames {
        untyped: crate::untyped_records::of(mir),
        views: HashSet::new(),
    };
    let mut pending = Vec::new();
    for_each_value_flow_into_parts(mir, |source, slot| {
        // A literal is a dictionary until it is stored.
        let is_literal = matches!(mir.types.get(source), Some(Type::Dict(..)))
            && matches!(mir.types.get(slot), Some(Type::Class { .. }));
        if !is_literal {
            pending.push((source, slot));
        }
    });
    let mut seen = HashSet::new();
    while let Some((source, slot)) = pending.pop() {
        if source != slot && seen.insert((source, slot)) {
            meet(mir, source, slot, &mut pending, &mut found);
        }
    }
    found
}

/// Adds what it makes of a record in `source` that it is handed to `slot`: the names, or
/// further types that meet, to `pending`.
fn meet(
    mir: &Mir,
    source: TypeId,
    slot: TypeId,
    pending: &mut Vec<(TypeId, TypeId)>,
    found: &mut OtherNames,
) {
    let (Some(held), Some(wanted)) = (mir.types.get(source), mir.types.get(slot)) else {
        return;
    };
    match (held, wanted) {
        (Type::Optional(inner, _), _) => pending.push((*inner, slot)),
        (_, Type::Optional(inner, _)) => pending.push((source, *inner)),
        (Type::Union(arms), _) => pending.extend(arms.iter().map(|arm| (*arm, slot))),
        // An arm of its own type is the one it enters.
        (_, Type::Union(arms)) if arms.contains(&source) => {}
        (_, Type::Union(arms)) => pending.extend(
            arms.iter()
                .filter(|arm| is_object(mir, source) == is_object(mir, **arm))
                .map(|arm| (source, *arm)),
        ),
        (
            Type::Class {
                name: from,
                args: held_args,
            },
            Type::Class {
                name: to,
                args: wanted_args,
            },
        ) => {
            pending.extend(held_args.iter().copied().zip(wanted_args.iter().copied()));
            if from != to && found.views.insert((*from, *to)) {
                pending.extend(record_fields(mir, *to).into_iter().filter_map(|field| {
                    Some((record_field_type(mir, *from, field.name)?, field.ty))
                }));
            }
        }
        // `untyped_records` says which of these leave the record reached.
        (Type::Unknown | Type::TypeParam { .. }, _)
        | (_, Type::Unknown | Type::TypeParam { .. }) => {}
        // Nobody reaches an object there: `__init__` says it returns `None`.
        (_, Type::None(_)) => {}
        // A parameter gets what the caller gives it.
        (Type::Function(_), Type::Function(_)) if arity(held) == arity(wanted) => {
            for (own, other) in held.children().zip(wanted.children()) {
                pending.extend([(own, other), (other, own)]);
            }
        }
        _ if discriminant(held) == discriminant(wanted) && arity(held) == arity(wanted) => {
            pending.extend(held.children().zip(wanted.children()));
        }
        _ => {
            found.untyped.extend(record_name(held));
            found.untyped.extend(record_name(wanted));
            let parts = held.children().chain(wanted.children());
            found
                .untyped
                .extend(crate::untyped_records::records_within(mir, parts));
        }
    }
}

/// How many types `ty` is made of.
fn arity(ty: &Type) -> usize {
    ty.children().count()
}

/// The record `ty` is.
const fn record_name(ty: &Type) -> Option<Symbol> {
    if let Type::Class { name, .. } = ty {
        Some(*name)
    } else {
        None
    }
}

/// Whether a value of type `ty` is an object with properties of its own.
fn is_object(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::Class { .. } | Type::Dict(..)))
}
