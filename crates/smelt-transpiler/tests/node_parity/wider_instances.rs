//! Instances of a generic class that the program sees, and writes, at a wider type
//! argument.

use crate::common::TestResult;
use crate::verify_node_parity;

/// Rule: an inherited override takes the type arguments of the class that inherits it.
#[test]
fn an_inherited_override_takes_its_type_arguments() -> TestResult {
    verify_node_parity("inherited_override_of_a_generic_method")
}
