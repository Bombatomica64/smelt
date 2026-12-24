//! Functions read through a callable interface or another signature.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A function of fewer parameters than the type it is read through answered
/// the type's count, and a callable interface had no length to read.
#[test]
fn a_function_keeps_the_length_it_was_created_with() -> TestResult {
    verify_node_parity("function_lengths")
}

/// The call passed the interface's default, an inert function, in place of the
/// one the source wrote: a silently wrong answer.
#[test]
fn a_function_is_passed_as_a_callable_interface() -> TestResult {
    verify_node_parity("callable_interface_arguments")
}

/// Every kind of function in every place: a default parameter kept the count of
/// the type it is stored as, and a function converted to a wider optional the
/// count of the wider type. Conversions keep `===` too.
#[test]
fn every_conversion_hands_on_the_length() -> TestResult {
    verify_node_parity("function_length_table")
}
