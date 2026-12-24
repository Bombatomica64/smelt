//! A Python `int` or `bool` stored where a `float` is declared.

use crate::common::{TestResult, ensure};
use crate::verified_difference;

/// Every slot declared `float` holds the `float` its value equals, and an
/// `int` past the range of a `float` raises instead of becoming infinity.
/// `CPython` keeps the `int` and prints it as one: a decided difference
/// (`docs/python-differences.md`).
#[test]
fn an_int_in_a_float_slot_is_the_float() -> TestResult {
    let sources = verified_difference("int_in_a_float_slot")?;
    ensure(
        sources.contains("f(3.0)") && sources.contains("Point::new(1.0,"),
        "a constant is not written as the `f64` it is",
    )?;
    ensure(
        !sources.contains(").to_f64_lossy()"),
        "an `int` past the range of a `float` rounds to infinity",
    )
}

/// The same where the `float` is an arm of the slot's union and the `int` one of
/// the value's: each arm goes where the slot declares it.
#[test]
fn an_int_arm_in_a_float_union_is_the_float() -> TestResult {
    let sources = verified_difference("int_in_a_float_union")?;
    ensure(
        !sources.contains("\"number | string\", \"number\""),
        "an `int` arm throws where the slot declares `float`",
    )
}
