//! Which types share their storage when a value of them is copied.
//!
//! A JavaScript or Python container is one object behind every name for it. The
//! backend gives such a type a handle whose `clone` shares the storage, so a
//! write through a copy is a write to the object. The rest are plain Rust values
//! (a tuple, an `IndexMap`): a write to a copy has
//! to be stored back to reach the place the copy was read from.

use smelt_hir::{SymbolInterner, Type, TypeId, TypeInterner};
use smelt_stdlib::StdlibClass;

/// Whether a write through a copy of a value of type `ty` reaches the value it
/// was copied from.
///
/// A class or an object shape counts: the backend makes a handle of each one a
/// field of which is written after construction (`smelt-codegen-rust`'s
/// `classify`), and this is only asked about a value that is written through.
#[must_use]
pub fn is_shared_handle(types: &TypeInterner, symbols: &SymbolInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(
            Type::List(_)
            | Type::Set(_)
            | Type::JsMap(..)
            | Type::Class { .. }
            | Type::Unknown
            | Type::PyValue,
        ) => true,
        Some(Type::Dict(key, _)) => !dict_renders_as_index_map(types, symbols, *key),
        Some(Type::Mapped(base)) => is_shared_handle(types, symbols, *base),
        // The copy holds the same object or list, and a scalar member takes no
        // write. A write by key through any other member rebuilds the copy from
        // its erased value (`emit_index_write` in the backend).
        Some(Type::Union(members)) => members.iter().all(|member| {
            matches!(types.get(*member), Some(Type::Class { .. } | Type::List(_)))
                || is_scalar(types, *member)
        }),
        _ => false,
    }
}

/// Whether an instance of the class `ty` can be a view of another.
///
/// Its arguments then mention the erased type or a type parameter: it can be a
/// view of one built at other arguments,
/// which converts the fields it hands out ([`crate::Rvalue::StoreBack`]).
#[must_use]
pub fn may_be_view(types: &TypeInterner, ty: TypeId) -> bool {
    matches!(
        types.get(ty),
        Some(Type::Class { args, .. }) if args.iter().any(|arg| holds_unknown_type(types, *arg))
    )
}

/// Whether `ty` mentions the erased type or a type parameter, which may stand
/// for it.
fn holds_unknown_type(types: &TypeInterner, ty: TypeId) -> bool {
    types.get(ty).is_some_and(|kind| {
        matches!(kind, Type::Unknown | Type::TypeParam { .. })
            || kind
                .children()
                .into_iter()
                .any(|child| holds_unknown_type(types, child))
    })
}

/// Whether a value of type `ty` has no part a write can change.
#[must_use]
pub fn is_scalar(types: &TypeInterner, ty: TypeId) -> bool {
    matches!(
        types.get(ty),
        Some(
            Type::Bool
                | Type::Int
                | Type::PyInt
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::Float
                | Type::String
                | Type::PyStr
                | Type::Symbol
                | Type::None(_)
        )
    )
}

/// Returns whether a dictionary keyed by `key_ty` must use JavaScript `Map` key
/// equality.
///
/// A hashed map is correct for primitive key spaces, but JavaScript Map
/// compares objects and functions by identity and treats `NaN` as equal to
/// itself. Dictionaries keyed by erased, generic, or object-like values
/// therefore use the generated linear `SmeltJsMap` runtime container.
#[must_use]
pub fn dict_key_uses_js_key_map(
    types: &TypeInterner,
    symbols: &SymbolInterner,
    key_ty: TypeId,
) -> bool {
    match types.get(key_ty) {
        // A mapped type is stored and rendered as its base.
        Some(Type::Mapped(base)) => dict_key_uses_js_key_map(types, symbols, *base),
        // A bigint key hashes by value, which is SameValueZero for bigints.
        Some(
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::PyValue
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::PyStr,
        ) => false,
        Some(Type::Float) => true,
        // A property-key record (`Record<K, V>` with a type-parameter key, or
        // one holding symbols) is a `SmeltPropKeyRecord<_>`, which answers the
        // `SmeltJsMap` method surface over `SmeltPropKey` keys (see
        // `is_prop_key_record_key`). A symbol key compares by identity like
        // any `SmeltJsKeyEq` key.
        Some(Type::PropKey | Type::Symbol) => true,
        Some(Type::Optional(inner, _) | Type::Future(inner)) => {
            dict_key_uses_js_key_map(types, symbols, *inner)
        }
        Some(Type::Union(items)) => items
            .iter()
            .any(|item| dict_key_uses_js_key_map(types, symbols, *item)),
        // A tuple of record keys is a record key (`dict_key_uses_smelt_record`),
        // and so is a frozen set.
        Some(Type::Tuple(_) | Type::Class { .. })
            if dict_key_uses_smelt_record(types, symbols, key_ty) =>
        {
            false
        }
        Some(
            Type::Unknown
            | Type::IndexedAccess { .. }
            | Type::TypeParam { .. }
            | Type::Never
            | Type::List(_)
            | Type::Set(_)
            | Type::Dict(_, _)
            | Type::JsMap(_, _)
            | Type::Tuple(_)
            | Type::Function(_)
            | Type::Generator { .. }
            | Type::GeneratorResult { .. }
            | Type::Class { .. },
        )
        | None => true,
        Some(Type::None(_)) => false,
    }
}

/// Returns whether a `Type::Dict` keyed by `key_ty` renders as the
/// insertion-ordered `indexmap::IndexMap`.
///
/// That is every dict that is neither the identity-bearing `SmeltRecord` (a
/// string-keyed dict in a program carrying the erased carrier) nor the
/// `SmeltJsMap` of a non-primitive key space. Both of those are already
/// insertion-ordered; this is the hashed container for the rest, and it must
/// keep the same order, since Python dicts and JavaScript objects both iterate
/// in insertion order.
#[must_use]
pub fn dict_renders_as_index_map(
    types: &TypeInterner,
    symbols: &SymbolInterner,
    key_ty: TypeId,
) -> bool {
    !dict_key_uses_js_key_map(types, symbols, key_ty)
        && !dict_key_uses_smelt_record(types, symbols, key_ty)
}

/// Returns whether a `Type::Dict` keyed by `key_ty` renders as `SmeltRecord`.
///
/// A dict keyed by a string, an integer or a boolean is a JavaScript object or a Python `dict`, and both are
/// reference values: `a = d` aliases one container, and a write through
/// either name is seen through the other, as a function that mutates its dict
/// argument is seen by its caller. `SmeltRecord` is the shared, ordered,
/// `Rc`-backed container, as `SmeltList` is for lists. Its key order is the
/// program's: JavaScript own-key order, or a Python program's insertion order
/// (the runtime's `js_key_order` flag).
///
/// A tuple of such keys (`dict[tuple[str, int], V]`, which only a Python
/// program spells: a JavaScript object's keys are strings, and a `Map` is a
/// `JsMap`) is one too: a Python tuple hashes and compares by value, which
/// the runtime's tuple `SmeltPropertyKey` implements (up to six members). So are
/// a `tuple[T, ...]` of them and any `frozenset`, by their own impls.
#[must_use]
pub fn dict_key_uses_smelt_record(
    types: &TypeInterner,
    symbols: &SymbolInterner,
    key_ty: TypeId,
) -> bool {
    match types.get(key_ty) {
        Some(Type::String | Type::PyStr | Type::Int | Type::PyInt | Type::Bool) => true,
        Some(Type::Tuple(items)) => {
            (1..=6).contains(&items.len())
                && items
                    .iter()
                    .all(|item| dict_key_uses_smelt_record(types, symbols, *item))
        }
        Some(Type::Class { name, args }) => {
            match symbols
                .get(*name)
                .and_then(smelt_stdlib::typescript_stdlib_class)
            {
                Some(StdlibClass::PyFrozenSet) => true,
                Some(StdlibClass::PyTuple) => args
                    .iter()
                    .all(|item| dict_key_uses_smelt_record(types, symbols, *item)),
                _ => false,
            }
        }
        _ => false,
    }
}
