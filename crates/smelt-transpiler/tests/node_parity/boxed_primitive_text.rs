//! The text of a `String` or `Number` object with properties of its own.

use crate::common::TestResult;
use crate::verify_node_parity;

/// Behaviour, against Node: `String(e)`, a template, `+`, `toString`, `join` and
/// the text of a list give the text the object holds, for an `e` typed as an
/// intersection of `string` with an object type. They gave `[object Object]`.
#[test]
fn boxed_primitive_text() -> TestResult {
    verify_node_parity("boxed_primitive_text")
}

/// Behaviour, against Node: arithmetic, a comparison, an index, a `string` slot
/// and `JSON.stringify` read the primitive a wrapper holds. Arithmetic gave
/// `NaN`, and a `string` slot `[object Object]`.
#[test]
fn boxed_primitive_reads() -> TestResult {
    verify_node_parity("boxed_primitive_reads")
}
