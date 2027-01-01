//! Where a Python `bool` is stored as an `int`.

use crate::{Step, Type, TypeId, TypeInterner};

/// Whether a `source` stored in a `slot` puts a `bool` where an `int` is declared.
///
/// It does by itself, or as a part of the value (`tuple[bool, str]` in a
/// `tuple[int, str]`). A slot that has a `bool` of its own (`bool | int`) keeps
/// it as that.
#[must_use]
pub fn bools_at_ints(types: &TypeInterner, source: TypeId, slot: TypeId) -> bool {
    parts_at_ints(types, (source, slot), &|ty| {
        types.get(ty) == Some(&Type::Bool)
    })
}

/// Whether the first of `ends` stored in a slot of the second puts a value of a
/// type `is_narrower` names where an `int` is declared, by itself or as a part.
pub fn parts_at_ints(
    types: &TypeInterner,
    ends: (TypeId, TypeId),
    is_narrower: &dyn Fn(TypeId) -> bool,
) -> bool {
    types.search_pairs(ends, |(source, slot), from, to| {
        if source == slot {
            return Step::Past;
        }
        match (from, to) {
            (_, Type::PyInt) if is_narrower(source) => Step::Found,
            (Type::Optional(inner, _), Type::Optional(place, _)) => {
                Step::Each(vec![(*inner, *place)])
            }
            (_, Type::Optional(place, _)) => Step::Each(vec![(source, *place)]),
            (Type::Union(arms), _) => Step::Each(arms.iter().map(|arm| (*arm, slot)).collect()),
            (_, Type::Union(arms)) if arms.iter().any(|arm| types.get(*arm) == Some(from)) => {
                Step::Past
            }
            (_, Type::Union(arms)) => Step::Each(arms.iter().map(|arm| (source, *arm)).collect()),
            (Type::List(_), Type::List(_))
            | (Type::Set(_), Type::Set(_))
            | (Type::Dict(..), Type::Dict(..)) => Step::Into,
            (Type::Tuple(parts), Type::Tuple(places)) if parts.len() == places.len() => Step::Into,
            _ => Step::Past,
        }
    })
}
