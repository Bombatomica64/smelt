//! Records that hold functions, given to a generic function.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `note("a", { back: () => 7 })` did not compile when the call stood in a
/// closure.
#[test]
fn a_generic_function_answers_a_record_of_functions() -> TestResult {
    verify_node_parity("records_of_functions")
}

/// The functions are optional, and the record comes from another one.
#[test]
fn a_record_of_optional_functions_passes_through() -> TestResult {
    verify_node_parity("records_of_optional_functions")
}
