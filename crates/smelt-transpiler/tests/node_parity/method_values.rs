//! A class method read as a value.

use crate::common::TestResult;
use crate::verify_node_parity;

/// The read is returned, passed, or answered by a subclass, in a program with no
/// other erased value: it was refused wherever it was not assigned first.
#[test]
fn returned_method_value() -> TestResult {
    verify_node_parity("returned_method_value")
}
