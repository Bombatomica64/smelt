//! `instanceof` on the classes and the operands it used to refuse.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `instanceof Object` and `instanceof Function` were refused.
#[test]
fn an_object_is_an_instance_of_the_roots() -> TestResult {
    verify_node_parity("root_instances")
}

/// A list or a function on the left was refused, as was `Event` on the right.
#[test]
fn instanceof_asks_a_value_of_any_type() -> TestResult {
    verify_node_parity("instance_operands")
}
