//! A type parameter whose value is `null` or `undefined` itself.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `x ?? d` on a `T | undefined` kept the `null` of a `T` that is
/// `number | null`.
#[test]
fn a_fallback_replaces_an_absent_type_parameter() -> TestResult {
    verify_node_parity("absent_type_parameter_fallback")
}

/// The same in closures, over both absences and into a wider type.
#[test]
fn a_fallback_asks_the_value_in_every_form() -> TestResult {
    verify_node_parity("absent_type_parameter_forms")
}

/// `x === undefined`, `typeof x` and `String(x)` on a `T | null` answered for
/// `null` when `T` was `undefined`.
#[test]
fn a_test_of_an_optional_type_parameter_asks_the_value() -> TestResult {
    verify_node_parity("absent_type_parameter_tests")
}

/// An optional type parameter that a generic function returns.
#[test]
fn a_returned_type_parameter_keeps_its_absence() -> TestResult {
    verify_node_parity("absent_type_parameter_results")
}

/// A list, a map and a record come back as themselves without being read, and a
/// union asks the arm it holds.
#[test]
fn only_a_value_that_can_be_absent_is_asked() -> TestResult {
    verify_node_parity("absent_type_parameter_values")
}
