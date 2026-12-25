//! `console.log` of functions, alone and inside other values.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A function prints its name wherever it is held.
#[test]
fn a_function_prints_its_name() -> TestResult {
    verify_node_parity("printed_functions")
}
