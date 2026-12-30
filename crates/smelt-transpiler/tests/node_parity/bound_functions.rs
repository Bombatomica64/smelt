//! Functions made by `Function.prototype.bind`.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A bound function answered the count its type implies, and no name.
#[test]
fn a_bound_function_reports_what_its_target_does() -> TestResult {
    verify_node_parity("bound_function_lengths")
}

/// The target may be a parameter, a list element, a method or erased.
#[test]
fn a_bound_function_reads_a_target_known_at_run_time() -> TestResult {
    verify_node_parity("bound_function_targets")
}

/// A bound rest function took one element where it needs a list, and an
/// argument past the last parameter was refused.
#[test]
fn a_bound_function_keeps_its_rest_and_optional_parameters() -> TestResult {
    verify_node_parity("bound_function_calls")
}

/// A spread bound the whole list to one parameter.
#[test]
fn bind_takes_spread_arguments() -> TestResult {
    verify_node_parity("bound_function_arguments")
}

/// A function erased or adapted first answered its new type's length, and no
/// name, in a program that reads neither off a typed function.
#[test]
fn an_erased_function_keeps_its_length_and_name() -> TestResult {
    verify_node_parity("erased_function_properties")
}

/// A named closure over a borrowed callback did not compile in a program that
/// reads a function's name, and a local assigned a second function answered the
/// length of the first.
#[test]
fn a_closure_over_a_callback_keeps_its_length_and_name() -> TestResult {
    verify_node_parity("captured_callback_identity")
}

/// Behaviour, against Node: `f.call(receiver)` in a `try` and outside one, for a
/// function that may throw. It was Rust that does not compile.
#[test]
fn a_bound_function_throws_what_the_function_throws() -> TestResult {
    verify_node_parity("bound_function_that_throws")
}
