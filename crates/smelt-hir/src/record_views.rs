//! When an object of one record type is, as it is, a record of another.
//!
//! A `Point` handed to a slot of type `Named` stays the one object only where
//! the generated Rust can answer every property of `Named` from what the
//! `Point` stores; elsewhere the conversion builds a new object. Codegen asks
//! which of the two it is when it plans its views
//! (`structural_views::view_instance`), and the TypeScript frontend asks when
//! it types an expression that answers one of two records (`a ?? b`): both ask
//! [`slot_of`] about each stored property and [`seen_as`] about the records they
//! hold. Codegen also sees an object as a record with an optional property the
//! object has no field for, which depends on every conversion of the program;
//! neither [`slot_of`] nor [`seen_in_place`] does.

use crate::{Type, TypeId, TypeInterner};

/// Whether an object can be seen in place as a record with `properties`: for
/// each, the type the object stores it at, `None` where it stores no such
/// property, and the type the record declares.
///
/// A property the object lacks has no place to lend, though the record declare
/// it optional. A record that declares nothing is not a view.
#[must_use]
pub fn seen_in_place(
    types: &TypeInterner,
    properties: impl IntoIterator<Item = (Option<TypeId>, TypeId)>,
) -> bool {
    let mut properties = properties.into_iter().peekable();
    properties.peek().is_some()
        && properties.all(|(held, wanted)| {
            held.is_some_and(|held| held == wanted || property_widens(types, held, wanted))
        })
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

/// The type an object has and the one it is seen as.
pub type RecordPair = (TypeId, TypeId);

/// How an object answers one property of the record it is seen as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// By its own field, a getter or a method, or by keeping that it is missing.
    Stored,
    /// By its field, which holds a record of the first type and is read as the
    /// second: the reader gets a view of that record.
    Nested(TypeId, TypeId),
    /// By nothing: the types are unlike.
    Apart,
}

/// The [`Slot`] of a property that is stored at `held` and seen at `wanted`.
#[must_use]
pub fn slot_of(types: &TypeInterner, held: TypeId, wanted: TypeId) -> Slot {
    if held == wanted || property_widens(types, held, wanted) {
        return Slot::Stored;
    }
    nested_records(types, held, wanted).map_or(Slot::Apart, |(own, seen)| Slot::Nested(own, seen))
}

/// The record a property stored at `held` holds and the one it is read as at
/// `wanted`: `(Cell, Link)` for `next?: Cell` seen as `next?: Link`.
///
/// Among the arms of a union only one can be the record read: with two, which one
/// an object enters is decided as the value is converted.
#[must_use]
pub fn nested_records(
    types: &TypeInterner,
    held: TypeId,
    wanted: TypeId,
) -> Option<(TypeId, TypeId)> {
    match (types.get(held)?, types.get(wanted)?) {
        (Type::Optional(stored, own), Type::Optional(seen, asked)) if own == asked => {
            nested_records(types, *stored, *seen)
        }
        (Type::Class { .. }, Type::Optional(seen, _)) => nested_records(types, held, *seen),
        (Type::Class { .. }, Type::Union(items)) => {
            nested_arm(types, items).and_then(|(_, arm)| nested_records(types, held, arm))
        }
        (Type::Class { name, .. }, Type::Class { name: seen, .. }) if name != seen => {
            Some((held, wanted))
        }
        _ => None,
    }
}

/// The one arm of the union `items` that is a record, with its position.
#[must_use]
pub fn nested_arm(types: &TypeInterner, items: &[TypeId]) -> Option<(usize, TypeId)> {
    let mut records = items
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, arm)| matches!(types.get(*arm), Some(Type::Class { .. })));
    records.next().filter(|_| records.next().is_none())
}

/// Whether a property stored at `held` may be read at `wanted` as the records it holds.
///
/// Each is seen as another type: those of [`nested_records`], and an arm of a union that
/// is a record where `wanted` has another record arm.
///
/// Which arm a record enters depends on its properties, which are not asked here, so
/// this holds of more than codegen shows in place.
#[must_use]
pub fn may_hold_records_seen(types: &TypeInterner, held: TypeId, wanted: TypeId) -> bool {
    let is_record = |ty: &TypeId| matches!(types.get(*ty), Some(Type::Class { .. }));
    let enters = |arm: &TypeId, items: &[TypeId]| {
        items.contains(arm) || is_record(arm) && items.iter().any(is_record)
    };
    if held == wanted {
        return false;
    }
    match (types.get(held), types.get(wanted)) {
        (Some(Type::Optional(stored, own)), Some(Type::Optional(seen, asked))) => {
            own == asked && may_hold_records_seen(types, *stored, *seen)
        }
        (Some(Type::Union(_) | Type::Class { .. }), Some(Type::Optional(seen, _))) => {
            may_hold_records_seen(types, held, *seen)
        }
        (Some(Type::Union(arms)), Some(Type::Union(items))) => {
            arms.iter().all(|arm| enters(arm, items))
        }
        (Some(Type::Class { .. }), Some(Type::Union(items))) => enters(&held, items),
        _ => nested_records(types, held, wanted).is_some(),
    }
}

/// The most pairs of records [`seen_as`] follows. A generic record may hold itself
/// at ever larger type arguments (`Box<T>` a `Box<Box<T>>`), which is a new pair
/// each time.
const MOST_PAIRS: usize = 64;

/// The pairs of records reached by reads through a view of `pair`, that pair first.
///
/// They are there when the view answers every property on the way. `None` when one
/// has no answer, and past [`MOST_PAIRS`]: the object is then converted, as one of
/// unlike types is.
///
/// `slots` answers the properties of a pair, `None` for two types that are no
/// records of that kind.
///
/// A record that holds itself asks for its own pair again, which is taken for a view
/// while it is asked. `proofs/src/Seen.antt` proves that this is no circle in the
/// argument: no chain of reads, however long, comes to a property without an answer.
pub fn seen_as(
    pair: RecordPair,
    mut slots: impl FnMut(RecordPair) -> Option<Vec<Slot>>,
) -> Option<Vec<RecordPair>> {
    let mut reached = vec![pair];
    let mut next = 0;
    while let Some(found) = reached.get(next).copied() {
        next = next.saturating_add(1);
        for slot in slots(found)? {
            match slot {
                Slot::Stored => {}
                Slot::Nested(own, seen) if reached.contains(&(own, seen)) => {}
                Slot::Nested(own, seen) if reached.len() < MOST_PAIRS => reached.push((own, seen)),
                Slot::Nested(..) | Slot::Apart => return None,
            }
        }
    }
    Some(reached)
}
