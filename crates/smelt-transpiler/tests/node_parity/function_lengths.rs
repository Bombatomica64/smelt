//! `Function.prototype.length` of a function value.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A function of fewer parameters than the type it is read through answered
/// the type's count, and a callable interface had no length to read.
#[test]
fn a_function_keeps_the_length_it_was_created_with() -> TestResult {
    verify_node_parity("function_lengths")
}
