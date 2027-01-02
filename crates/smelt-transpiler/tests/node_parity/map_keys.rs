//! The entries a `Map` is made of, and the keys it finds one by.

use crate::common::TestResult;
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
