//! When an object of one record type is, as it is, a record of another.
//!
//! A `Point` handed to a slot of type `Named` stays the one object only where
//! the generated Rust can answer every property of `Named` from what the
//! `Point` stores; elsewhere the conversion builds a new object. Codegen asks
//! which of the two it is when it plans its views
//! (`structural_views::view_instance`), and the TypeScript frontend asks when
//! it types an expression that answers one of two records (`a ?? b`): both ask
//! [`seen_in_place`].

use crate::{Absence, Type, TypeId, TypeInterner};

/// Whether an object can be seen in place as a record with `properties`: for
/// each, the type the object stores it at, `None` where it stores no such
/// property, and the type the record declares.
///
/// A property the object lacks may be one the record says can be missing
/// ([`may_lack`]): the object keeps what is written there. A record that declares
/// nothing is not a view.
#[must_use]
pub fn seen_in_place(
    types: &TypeInterner,
    properties: impl IntoIterator<Item = (Option<TypeId>, TypeId)>,
) -> bool {
    let mut properties = properties.into_iter().peekable();
    properties.peek().is_some()
        && properties.clone().any(|(held, _)| held.is_some())
        && properties.all(|(held, wanted)| {
            held.map_or_else(
                || may_lack(types, wanted),
                |held| held == wanted || property_widens(types, held, wanted),
            )
        })
}

/// Whether an object with no property at all reads as a value of `ty`:
/// `undefined` is one.
#[must_use]
pub fn may_lack(types: &TypeInterner, ty: TypeId) -> bool {
    matches!(
        types.get(ty),
        Some(Type::Optional(_, Absence::Undefined))
    )
}

/// Whether `ty` holds a callable anywhere.
#[must_use]
pub fn holds_callable(types: &TypeInterner, ty: TypeId) -> bool {
    types.get(ty).is_some_and(|kind| {
        matches!(kind, Type::Function(_))
            || kind.children().any(|child| holds_callable(types, child))
    })
}

/// Whether a property stored at type `held` can be seen at the wider type
/// `wanted` through a view that converts each access.
///
/// The widenings the generated Rust converts both ways without a copy of the
/// object: to `unknown` (the erased carrier, which every stored value erases
/// into), to an optional of the stored type (`n?: number` over `n: number`), and
/// to a union that has the stored type as an arm (`number | string` over
/// `number`). An `int32` widens to `number`. An optional widens in what it holds
/// when both sides have the same absence (`n?: number | string` over
/// `n?: number`). Otherwise the stored type is a plain value type: a union `held`
/// keeps the copying conversion, and so does a type parameter seen as a union's
/// arm, which is another Rust enum at each instance.
#[must_use]
pub fn property_widens(types: &TypeInterner, held: TypeId, wanted: TypeId) -> bool {
    if let (Some(Type::Optional(stored, own)), Some(Type::Optional(seen, asked))) =
        (types.get(held), types.get(wanted))
    {
        return own == asked && property_widens(types, *stored, *seen);
    }
    if held == wanted
        || matches!(
            types.get(held),
            Some(Type::Optional(..) | Type::Union(_) | Type::Unknown) | None
        )
    {
        return false;
    }
    match types.get(wanted) {
        Some(Type::Unknown) => true,
        Some(Type::Optional(inner, _)) => *inner == held || property_widens(types, held, *inner),
        Some(Type::Union(_)) if matches!(types.get(held), Some(Type::TypeParam { .. })) => false,
        Some(Type::Union(items)) => widened_arm(types, items, held).is_some(),
        _ => counts_as_number(types, held, wanted),
    }
}

/// Whether `held` is an integer width seen as TypeScript's `number`.
#[must_use]
pub fn counts_as_number(types: &TypeInterner, held: TypeId, wanted: TypeId) -> bool {
    matches!(
        (types.get(held), types.get(wanted)),
        (Some(Type::FixedInt(_)), Some(Type::Float))
    )
}

/// The arm of the union `items` a value stored at `held` enters: its own type,
/// else the `number` an integer is.
#[must_use]
pub fn widened_arm(types: &TypeInterner, items: &[TypeId], held: TypeId) -> Option<usize> {
    items.iter().position(|item| *item == held).or_else(|| {
        items
            .iter()
            .position(|item| counts_as_number(types, held, *item))
    })
}
