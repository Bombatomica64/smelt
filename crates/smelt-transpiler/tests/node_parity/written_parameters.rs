//! Values a function writes into for its caller.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: the caller sees what a function writes into a value it
/// was given, where the write is two calls away, in a callback, in functions that
/// call each other, or in an operation that can throw. It does not see what goes
/// into another value the function gave its parameter.
#[test]
fn written_parameters() -> TestResult {
    verified_program("written_parameters", &[]).map(drop)
}

/// Behaviour, against Node: a callback in a field declared as the record's own type
/// parameter runs once, and the caller sees what it writes.
///
/// `smelt_mir::written_parameters` reads the declared type of a called field, which
/// is no function there. It need not resolve it: such a field is read into a
/// variable of the function's type first, and the call goes through that.
#[test]
fn generic_field_callbacks() -> TestResult {
    verified_program("generic_field_callbacks", &[]).map(drop)
}

/// Behaviour, against Node: a list of callbacks and one that may be absent, beside a
/// list the function writes, which its caller holds at another element type.
///
/// Types: the function borrows the list of callbacks, and the call that converts the
/// written list lends it as every other call does; by value it does not compile.
#[test]
fn callbacks_beside_a_list() -> TestResult {
    let program = verified_program("callbacks_beside_a_list", &[])?;
    ensure(
        program.contains("extra: T, tests: &SmeltList<"),
        "`sift` borrows its tests",
    )
}

/// Behaviour, against Node: a static method gives the same answers called by name and
/// through a class read off an untyped instance, also with a list it writes and with
/// remaining arguments. An inherited static setter keeps the list it is given.
///
/// Types: the static method borrows what it only reads, and the untyped call lends
/// it; by value it does not compile.
#[test]
fn static_method_through_untyped() -> TestResult {
    let program = verified_program("static_method_through_untyped", &[])?;
    ensure(
        program.contains("fn total(xs: &SmeltList<f64>, label: &JsString)"),
        "`total` borrows its list and its label",
    )
}

/// Behaviour, against Node: `Object.assign` between dictionaries that closures share
/// and an untyped function writes, where the target is a source too, frozen or not. No
/// guard of the shared variable is open while the entries are read or refused.
#[test]
fn captured_dictionaries_assigned() -> TestResult {
    verified_program("captured_dictionaries_assigned", &[]).map(drop)
}

/// Behaviour, against Node: the other writes of such a dictionary, where the value,
/// the key or the loop around it reads the same variable: an index and a compound
/// assignment, `delete`, a spread, `for…in`, `Object.entries` and a destructuring,
/// before and after an untyped function writes it, and frozen.
#[test]
fn shared_dictionary_writes() -> TestResult {
    verified_program("shared_dictionary_writes", &[]).map(drop)
}

/// Behaviour, against Node: `==`, `===` and `Object.is` of parameters of every kind,
/// which a function that only compares them borrows.
///
/// Types: each side of the Rust `==` is the value and not the borrow of it; mixed, the
/// program does not compile.
#[test]
fn borrowed_values_compared() -> TestResult {
    let program = verified_program("borrowed_values_compared", &[])?;
    ensure(
        program.contains("fn erased(a: &SmeltUnknown, b: &SmeltUnknown)"),
        "`erased` borrows what it compares",
    )
}
