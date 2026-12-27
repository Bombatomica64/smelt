//! Assignments to a pattern, and the defaults of a pattern.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `[a, b = 1] = xs` ignored the default and `[a, ...rest] = xs` the rest, both
/// silently; `({ a } = o)` was refused.
#[test]
fn an_assignment_takes_the_defaults_and_the_rest_of_its_pattern() -> TestResult {
    verify_node_parity("pattern_assignment_defaults")
}

/// The assignment is the right side when its value is read. Iterables, module
/// variables, properties of `this`, swaps and computed keys.
#[test]
fn an_assignment_to_a_pattern_is_its_right_side() -> TestResult {
    verify_node_parity("pattern_assignment_values")
}

/// A default replaces `undefined`, never a `null`: one the type names, or one a
/// type parameter holds.
#[test]
fn a_default_keeps_null() -> TestResult {
    verify_node_parity("pattern_defaults_keep_null")
}

/// The same in an assignment.
#[test]
fn a_default_of_a_type_parameter_keeps_null() -> TestResult {
    verify_node_parity("pattern_assignment_type_parameters")
}

/// A default replaces `undefined` and leaves `null`, in a tuple too.
#[test]
fn null_under_a_pattern_default_stays() -> TestResult {
    verify_node_parity("null_under_pattern_defaults")
}
