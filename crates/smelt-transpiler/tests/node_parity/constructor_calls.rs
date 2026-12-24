//! Calls that name a class's own code: `new C(..)`, `super(..)` and
//! `super.method(..)`.

use crate::common::TestResult;
use crate::verify_node_parity;

/// Rest parameters, spreads, omitted arguments and implicit constructors.
#[test]
fn constructor_arguments_bind_as_a_calls() -> TestResult {
    verify_node_parity("constructor_arguments")
}

/// Lists, sets, maps and objects a constructor writes are the caller's, and
/// `super.method(..)` takes rest arguments.
#[test]
fn constructors_write_the_callers_collections() -> TestResult {
    verify_node_parity("constructor_collections")
}
