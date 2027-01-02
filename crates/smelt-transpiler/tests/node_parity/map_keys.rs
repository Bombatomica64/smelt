//! The entries a `Map` is made of, and the keys it finds one by.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `set`, `get`, `has` and `delete` on a map whose key
/// is a union, with a key of one arm and with one of the union, and inside a
/// `try`, in a closure too. A store was left out, and a removal found nothing,
/// where the key's own type was not exactly the map's.
#[test]
fn map_keys_of_a_union() -> TestResult {
    verified_program("map_keys_of_a_union", &[]).map(|_| ())
}

/// Behaviour, against Node: `new Map([..])` takes an array that is not written as pairs
/// alone, as any other list of entries: spreads, variables and calls that hold a pair,
/// and a mix of them, with a declared entry type or without.
#[test]
fn map_entries_of_a_mixed_array() -> TestResult {
    verified_program("map_entries_of_a_mixed_array", &[]).map(drop)
}

/// Behaviour, against Node: a `Map` lists, copies and deletes a key spelled like one of
/// the names Smelt marks objects with as any other key, also through `unknown`. A weak
/// map is still one, and an instance or a child of a prototype still lists no mark.
///
/// On the same source: no listing of a `Map` tests its keys.
#[test]
fn map_keys_spelled_like_marks() -> TestResult {
    let program = verified_program("map_keys_spelled_like_marks", &[])?;
    ensure(
        !program.contains("typed.iter().filter(")
            && !program.contains("smelt_own_js_map_entries(&mixed"),
        "a listing of a `Map` tests its keys",
    )
}

/// Behaviour, against Node: a `Map` and a `Set` answer alike below, at and above the
/// size from which they have a hash table, for every kind of key. That covers `NaN` and
/// both zeros, deletes and writes while they are walked, aliases and copies.
#[test]
fn small_maps_and_sets() -> TestResult {
    verified_program("small_maps_and_sets", &[]).map(drop)
}
