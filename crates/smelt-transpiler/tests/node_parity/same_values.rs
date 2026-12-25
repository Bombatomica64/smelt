//! `Object.is` between values of different types.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `Object.is(maybe, 0)` of a `number | undefined` holding `-0` was `true`, and of
/// a `number | null` holding `NaN` was never `true`. A `string[] | null |
/// undefined` beside a number did not compile.
#[test]
fn object_is_compares_values_of_different_types() -> TestResult {
    verify_node_parity("object_is_across_types")
}
