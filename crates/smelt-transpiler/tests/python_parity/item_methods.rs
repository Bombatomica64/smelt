//! `thing[i]`, `del thing[i]` and `x in thing` of classes that write the
//! methods, and lookups by a key only running tells the type of.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `thing[i]` read, stored, updated and deleted,
/// and `x in thing`, through `__getitem__`, `__setitem__`, `__delitem__` and
/// `__contains__` of plain, generic and derived classes, each operand evaluated
/// once and in Python's order.
///
/// Types: the methods of `Registry[K, V]` keep its parameters.
#[test]
fn items_of_a_class() -> TestResult {
    let program = verified_program("item_methods")?;
    for signature in [
        "fn __getitem__(&self, key: K) -> Result<V, ",
        "fn __setitem__(&self, key: K, value: V)",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: `key in held` for a `key: object` finds the
/// key equal to it, `True` and `1.0` among `int` keys, and none of another
/// type; and the items of dicts keyed by numbers and tuples are read in a
/// program that has values of unknown type.
#[test]
fn keys_of_unknown_type() -> TestResult {
    verified_program("keys_of_unknown_type").map(drop)
}
