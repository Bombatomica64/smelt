//! Where a Python `bool` is stored as an `int`.

use crate::{Type, TypeId, TypeInterner};

/// Whether a `source` stored in a `slot` puts a `bool` where an `int` is declared.
///
/// It does by itself, or as a part of the value (`tuple[bool, str]` in a
/// `tuple[int, str]`). A slot that has a `bool` of its own (`bool | int`) keeps
/// it as that.
#[must_use]
pub fn bools_at_ints(types: &TypeInterner, source: TypeId, slot: TypeId) -> bool {
    if source == slot {
        return false;
    }
    let is_bool = |ty: TypeId| types.get(ty) == Some(&Type::Bool);
    let pairs = |sources: &[TypeId], slots: &[TypeId]| {
        sources.len() == slots.len()
            && sources
                .iter()
                .zip(slots)
                .any(|(part, place)| bools_at_ints(types, *part, *place))
    };
    let (Some(from), Some(to)) = (types.get(source), types.get(slot)) else {
        return false;
    };
    match (from, to) {
        (Type::Bool, Type::PyInt) => true,
        (Type::Optional(inner, _), Type::Optional(place, _)) => {
            bools_at_ints(types, *inner, *place)
        }
        (_, Type::Optional(place, _)) => bools_at_ints(types, source, *place),
        (Type::Union(arms), _) => arms.iter().any(|arm| bools_at_ints(types, *arm, slot)),
        (_, Type::Union(arms)) => {
            !arms
                .iter()
                .any(|arm| *arm == source || is_bool(source) && is_bool(*arm))
                && arms.iter().any(|arm| bools_at_ints(types, source, *arm))
        }
        (Type::List(part), Type::List(place)) | (Type::Set(part), Type::Set(place)) => {
            bools_at_ints(types, *part, *place)
        }
        (Type::Dict(key, value), Type::Dict(key_slot, value_slot)) => {
            pairs(&[*key, *value], &[*key_slot, *value_slot])
        }
        (Type::Tuple(parts), Type::Tuple(places)) => pairs(parts, places),
        _ => false,
    }
}
