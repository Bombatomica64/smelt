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

/// Behaviour, against `CPython`: every keyword of `json.dumps`, evaluated in the order
/// written, and the error each one may raise.
#[test]
fn json_dumps_keywords() -> TestResult {
    verify_python_parity("json_dumps_keywords")
}

/// Behaviour, against `CPython`: a slice of a `str` or a list asks a bound of no static type
/// what it is.
#[test]
fn untyped_slice_bounds() -> TestResult {
    verify_python_parity("untyped_slice_bounds")
}

/// Behaviour, against `CPython`: a slice bound that is `None` is the end where the step
/// begins or stops, and one of no static type is asked for its index once all are there.
#[test]
fn slice_bounds_of_none() -> TestResult {
    verify_python_parity("slice_bounds_of_none")
}

/// Behaviour, against `CPython`: a value of no static type is true as its class says, by
/// `__bool__`, else by `__len__`; what neither may answer raises.
#[test]
fn truth_of_untyped_values() -> TestResult {
    verify_python_parity("truth_of_untyped_values")
}

/// Behaviour, against `CPython`: `format` asks the `__format__` of an object, of a static
/// type or not, and its spec may be any `str`.
#[test]
fn formats_of_classes() -> TestResult {
    verify_python_parity("formats_of_classes")
}

/// Behaviour, against `CPython`: a lambda in a tuple, a list or a dictionary that does not
/// say what it takes is a function of any values.
#[test]
fn lambdas_in_displays() -> TestResult {
    verify_python_parity("lambdas_in_displays")
}

/// Behaviour, against `CPython`: an inner function calls one that a loop or a branch
/// defines later, and raises `NameError` where none did.
#[test]
fn inner_functions_in_blocks() -> TestResult {
    verify_python_parity("inner_functions_in_blocks")
}
