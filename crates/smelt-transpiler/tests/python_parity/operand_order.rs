//! What a write names, and when.

use crate::common::TestResult;
use crate::verify_python_parity;

/// An assignment evaluates its value first, then the object and the key, and
/// an augmented one reads its target before the value.
#[test]
fn assignment_order() -> TestResult {
    verify_python_parity("assignment_order")
}

/// A list, a dictionary, a set or an object changed in place through a field
/// leaves the field alone: it keeps what an argument put there.
#[test]
fn shared_receivers() -> TestResult {
    verify_python_parity("shared_receivers")
}

/// A property runs at its own place among the operands around it.
#[test]
fn getter_order() -> TestResult {
    verify_python_parity("getter_order")
}
