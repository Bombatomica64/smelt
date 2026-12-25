//! What a union still holds after tests and casts, against the arm TypeScript names.

use crate::common::TestResult;
use crate::verify_node_parity;

/// After a failed `Array.isArray(path)`, `path?.valueOf()` and `String(path)` were
/// read as the list TypeScript names there, though `null` and `undefined` are left.
#[test]
fn a_failed_test_leaves_the_whole_value() -> TestResult {
    verify_node_parity("rest_after_failed_tests")
}

/// A `Record<string, string>` was paired with a `Record<string, string[]>`. They
/// share the empty record only, and one object fills either.
#[test]
fn records_of_different_values_are_different_arms() -> TestResult {
    verify_node_parity("records_of_one_object")
}
