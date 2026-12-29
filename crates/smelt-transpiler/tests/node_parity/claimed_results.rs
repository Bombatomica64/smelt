//! Calls of a generic function whose result the checker types as a primitive, over a
//! value the function did not check (`docs/null-and-undefined.md`).
//!
//! Planted defects (2026-12-29, each restored after): a use that takes any value reads
//! the claimed type (`Slot::Any` answers no in `wide_reads`), seen by all six programs;
//! a use that needs the value takes the default instead of throwing, seen by all but
//! `claimed_item_types`.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_decided_difference};

/// Rule: a use that takes any value reads what the call answered.
///
/// Behaviour, against Node: `??`, `||`, a test, `typeof`, `===`, printing, a template,
/// JSON and a place typed `T | undefined` see the `undefined` of a missing key; a use
/// that needs the value throws a `TypeError`.
///
/// Type preservation, on the same source: the function answers a `number` as one.
#[test]
fn claimed_missing_values() -> TestResult {
    let program = verified_program("claimed_missing_values", &[])?;
    ensure(
        program.contains("SmeltUnknown::Number(smelt_value) => *smelt_value"),
        "a use that needs the number does not read one",
    )
}

/// The same through `T extends any[] ? T[number] : T`, a method of a generic class and
/// an assertion that is not true.
#[test]
fn claimed_item_types() -> TestResult {
    verified_program("claimed_item_types", &[]).map(drop)
}

/// The same through each link of a `?.` chain, and in a `let` written again.
#[test]
fn claimed_chains() -> TestResult {
    verified_program("claimed_chains", &[]).map(drop)
}

/// The same in a callback that answers a boolean, a value read twice of which only the
/// second read needs a number, a `let` without a type assigned in a branch, and a method.
#[test]
fn claimed_tests() -> TestResult {
    verified_program("claimed_tests", &[]).map(drop)
}

/// Rule: an operation that converts to a number converts a claimed one; a `+` between
/// numbers converts an absence and a boolean, and throws for a text.
///
/// Behaviour, against Node: operators, `Math`, `++` and the arguments of built-in
/// methods; a number method called on a missing number throws.
///
/// Type preservation, on the same source: the converted value is an `f64`.
#[test]
fn claimed_numbers() -> TestResult {
    let program = verified_program("claimed_numbers", &[])?;
    ensure(
        program.contains("SmeltUnknown::Undefined => f64::NAN"),
        "an operand of `+` is not converted where it is read",
    )
}

/// Rule: a missing value throws where it is handed on to a place that requires one, and
/// the error names it. A place with room for it takes it.
///
/// Node hands `undefined` on: `[get(user, "name")].length` is 1 there.
#[test]
fn claimed_values_handed_on() -> TestResult {
    verify_decided_difference("claimed_values_handed_on")
}
