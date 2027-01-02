//! The text of a `float`.

use crate::common::TestResult;
use crate::verify_python_parity;

/// `print`, `str`, `repr`, an f-string and a list's text over the range of a
/// double: powers of two, the switches to exponent form at 1e-4 and 1e16,
/// integers past 2^53, numbers halfway between two texts, subnormals.
#[test]
fn float_repr_sweep() -> TestResult {
    verify_python_parity("float_repr_sweep")
}

/// `round(x, n)` of 300,000 floats, against `CPython`: ties, halves, cents and every
/// size, to between two places before the point and six after it.
#[test]
fn round_of_many_floats() -> TestResult {
    verify_python_parity("round_of_many_floats")
}
