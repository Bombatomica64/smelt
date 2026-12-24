//! Calls that change an array argument.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: a call to a generic function whose body is shared
/// by every type, and which also pushes to an array argument, returns its value
/// at the caller's type: a `T`, a `T | null`, a tuple, a record, the array it
/// was given and a number; for a class, a number and a string.
///
/// Planted defect (2026-12-23, restored after): the result used as it is.
#[test]
fn a_mutating_call_returns_the_callers_type() -> TestResult {
    verified_program("result_of_a_mutating_call", &[])?;
    Ok(())
}

/// Behaviour, against Node: a `Map` or `Set` reached through an element, a
/// field or a lookup is changed where it is stored, not in a copy.
#[test]
fn collections_in_lists() -> TestResult {
    verified_program("collections_in_lists", &[])?;
    Ok(())
}
