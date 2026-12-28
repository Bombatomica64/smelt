//! An erased `null` at a type that has no `null` (`docs/null-and-undefined.md`).

use crate::common::TestResult;
use crate::{verified_program, verify_decided_difference};

/// Behaviour, against Node: the conversion throws a `TypeError` for every type
/// without `null` and at every place that converts, while a type with one, a
/// default and a truth test take the value.
#[test]
fn unchecked_null_throws() -> TestResult {
    verified_program("unchecked_null_throws", &[]).map(drop)
}

/// Behaviour, against Node: a conversion written directly in a `try`, with no
/// call around it, is caught there and runs its `finally`.
#[test]
fn unchecked_null_in_try() -> TestResult {
    verified_program("unchecked_null_in_try", &[]).map(drop)
}

/// The decided differences: a value that is only stored, computed with or
/// returned throws at the conversion, a `boolean` reads `false`, and a `null`
/// the source writes itself is the type's empty value.
#[test]
fn unchecked_null_differences() -> TestResult {
    verify_decided_difference("unchecked_null_differences")
}
