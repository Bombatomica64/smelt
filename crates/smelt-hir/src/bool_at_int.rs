//! Where a Python `bool` is stored as an `int`.

use crate::{Type, TypeId, TypeInterner};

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
    (source, slot): (TypeId, TypeId),
    is_narrower: &dyn Fn(TypeId) -> bool,
) -> bool {
    if source == slot {
        return false;
    }
    let at = |part: TypeId, place: TypeId| parts_at_ints(types, (part, place), is_narrower);
    let pairs = |sources: &[TypeId], slots: &[TypeId]| {
        sources.len() == slots.len()
            && sources
                .iter()
                .zip(slots)
                .any(|(part, place)| at(*part, *place))
    };
    let (Some(from), Some(to)) = (types.get(source), types.get(slot)) else {
        return false;
    };
    match (from, to) {
        (_, Type::PyInt) if is_narrower(source) => true,
        (Type::Optional(inner, _), Type::Optional(place, _)) => at(*inner, *place),
        (_, Type::Optional(place, _)) => at(source, *place),
        (Type::Union(arms), _) => arms.iter().any(|arm| at(*arm, slot)),
        (_, Type::Union(arms)) => {
            !arms
                .iter()
                .any(|arm| *arm == source || types.get(source) == types.get(*arm))
                && arms.iter().any(|arm| at(source, *arm))
        }
        (Type::List(part), Type::List(place)) | (Type::Set(part), Type::Set(place)) => {
            at(*part, *place)
        }
        (Type::Dict(key, value), Type::Dict(key_slot, value_slot)) => {
            pairs(&[*key, *value], &[*key_slot, *value_slot])
        }
        (Type::Tuple(parts), Type::Tuple(places)) => pairs(parts, places),
        _ => false,
    }
}
