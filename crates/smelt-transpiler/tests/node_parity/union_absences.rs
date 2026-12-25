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

/// `switch (typeof v)` leaves each case the arms of its label, `null` under
/// `"object"`, and the `default` what no label took.
#[test]
fn a_typeof_switch_narrows_a_nullable_union() -> TestResult {
    verify_node_parity("typeof_switch_of_nullable_unions")
}

/// `typeof v === "number"` on a union that may also be `null` or `undefined`.
#[test]
fn a_typeof_guard_narrows_a_nullable_union() -> TestResult {
    verify_node_parity("typeof_guards_of_nullable_unions")
}

/// A nullable union narrowed to fewer arms that may still be absent keeps each
/// absence, and a list read out of it is the same list.
#[test]
fn a_narrowed_union_keeps_its_absences() -> TestResult {
    verify_node_parity("narrowed_absences_of_unions")
}

/// Each absence, arm and element of a union keeps its own value and type: a
/// `default` after several labels, a narrowed value stored with its `null`, and
/// iterables of different kinds joined by `??` and `?:`.
#[test]
fn a_union_keeps_each_arm_apart() -> TestResult {
    verify_node_parity("arms_told_apart_in_unions")
}
