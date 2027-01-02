//! Builtins and methods of `str` that are given a value of no static type, and the
//! forms of them that take a tuple or a keyword.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_python_parity};

/// Behaviour, against `CPython`: `sort_keys=` and `ensure_ascii=` at every kind of key,
/// with the `TypeError` of keys that do not compare.
#[test]
fn json_dumps_options() -> TestResult {
    verify_python_parity("json_dumps_options")
}

/// Behaviour, against `CPython`: `startswith` and `endswith` with a tuple and with bounds,
/// and `casefold` of every code point.
///
/// Cost: affixes written in the call are compared as they are, with no list of them.
#[test]
fn text_affixes_and_folding() -> TestResult {
    let program = verified_program("text_affixes_and_folding")?;
    ensure(
        program.contains(".ends_with(\".md\")") && program.contains(".ends_with(\".txt\")"),
        "the affixes of a written tuple are not compared as they are",
    )
}

/// Behaviour, against `CPython`: the methods of a `str` ask an argument of no static type
/// what it is, and raise what `CPython` raises.
#[test]
fn text_methods_given_any() -> TestResult {
    verify_python_parity("text_methods_given_any")
}

/// Behaviour, against `CPython`: `round`, `min`, `max` and `abs` of values of no static
/// type answer a value of the type each has.
#[test]
fn numbers_of_any() -> TestResult {
    verify_python_parity("numbers_of_any")
}

/// Behaviour, against `CPython`: a sorted `str`, an empty dictionary for a parameter of two
/// types, an inner function with defaults that an earlier one calls, and a variable of the
/// module that a loop over nothing leaves as it was.
#[test]
fn small_python_gaps() -> TestResult {
    verify_python_parity("small_python_gaps")
}
