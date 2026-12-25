//! `null` and `undefined` in unions, and spread arguments of a computed callee.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A union with a function or record arm lost the `null` of `v?: A | B | null`,
/// and a `null` that came through `any` into `string | number[]` was `[]`.
#[test]
fn a_union_keeps_each_absent_value() -> TestResult {
    verify_node_parity("absences_of_wide_unions")
}

/// `(f ?? g)(...items)` was refused; an erased callee takes typed lists joined to
/// other arguments.
#[test]
fn a_computed_callee_takes_spread_arguments() -> TestResult {
    verify_node_parity("spread_through_computed_callees")
}
