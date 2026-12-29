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
