//! Values a function writes into for its caller.

use crate::common::TestResult;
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
