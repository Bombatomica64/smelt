//! Writes to a place written through a type assertion.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `list[0]! += 1`, `(o.v as number) = 2` and `[o.v!] = values` were refused:
/// only the bare place was a target.
#[test]
fn an_asserted_place_is_written_as_the_place() -> TestResult {
    verify_node_parity("asserted_assignment_targets")
}

/// `(o.v as number) += 1` on a `number | string` joins text when the place holds
/// text: an assertion checks nothing at run time.
#[test]
fn an_asserted_union_place_runs_the_operator_of_the_arm_it_holds() -> TestResult {
    verify_node_parity("asserted_union_targets")
}
