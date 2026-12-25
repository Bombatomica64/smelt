//! A generic function that writes a field of the generic object it is given.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `put<T>(box: Box<T>, value: T)` with a class and with an interface: the
/// caller reads the written value back at its own type.
#[test]
fn a_generic_function_writes_a_field_of_its_argument() -> TestResult {
    verify_node_parity("generic_field_writes")
}
