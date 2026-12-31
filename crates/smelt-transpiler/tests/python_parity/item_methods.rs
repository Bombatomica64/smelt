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

/// Behaviour, against `CPython`: a name, a list or a call beside one that binds
/// the name again or changes the list gives what it gives where it is written:
/// in `thing[i] = v`, `x in thing`, `f(g, *pair())`, `(g, *pair(), g)`,
/// arguments by name out of order, and a callable evaluated for its type.
///
/// Rule: two parts of an expression are evaluated in another order than the
/// source has only when neither changes what the other gives.
#[test]
fn values_beside_a_call_that_binds_them_again() -> TestResult {
    verified_program("evaluation_order")?;
    verified_program("print_asks_for_text_last").map(drop)
}
