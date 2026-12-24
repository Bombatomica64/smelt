//! `frozenset[T]` and `tuple[T, ...]`: immutable containers of any length.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Equal frozen sets are one set member and one dict key whatever the order of
/// their members, also inside one another; a `set` equals a frozen set.
#[test]
fn frozen_sets() -> TestResult {
    let sources = verified_program("frozen_sets")?;
    ensure(
        sources.contains("SmeltPrimSet<SmeltPyFrozenSet<SmeltPyInt>>"),
        "a set[frozenset[int]] should hold typed frozen sets",
    )
}

/// Slices, `+`, `*`, comparisons and lookups of a tuple of unknown length.
#[test]
fn variable_tuples() -> TestResult {
    let sources = verified_program("variable_tuples")?;
    ensure(
        sources.contains("SmeltPrimSet<SmeltPyTuple<SmeltPyInt>>"),
        "a set[tuple[int, ...]] should hold typed tuples",
    )
}

/// `str.join` reads any iterable of strings: a dict's keys, a set, a tuple, a
/// `str`, a deque, a generator.
#[test]
fn join_iterables() -> TestResult {
    verified_program("join_iterables").map(|_sources| ())
}

/// An enum member or a plain instance is one dict key and one set member, also
/// as an item of a tuple or a frozen set.
#[test]
fn instance_keys() -> TestResult {
    verified_program("instance_keys").map(|_sources| ())
}
