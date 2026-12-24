//! The text of a number.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `String(value)`, a template, `+`, `JSON.stringify` and `console.log` over the
/// range of a double: powers of two, the switches to exponent form, integers
/// past 2^53, numbers halfway between two texts, subnormals, random bits.
#[test]
fn number_text_sweep() -> TestResult {
    verify_node_parity("number_text_sweep")
}
