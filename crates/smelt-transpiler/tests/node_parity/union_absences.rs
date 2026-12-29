//! `null` and `undefined` in unions, and spread arguments of a computed callee.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity};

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

/// Behaviour, against Node: a `null` asserted into a union without an arm for it
/// is stored in a property, a list, a map, a variable, a result and a class's
/// field, is told by every test there, and throws where it is used as an object.
/// It was the default of another arm.
///
/// On the same source: a union no such value reaches has no option.
#[test]
fn an_asserted_absence_is_stored_in_a_union() -> TestResult {
    let program = verified_program("unchecked_unions", &[])?;
    let plain = generated_fn(&program, "plain")?;
    ensure(
        !plain.contains("Option<"),
        format!("nothing absent reaches this union:\n{plain}"),
    )
}

/// `Set<number | null> | number | null` and its like for maps and lists, narrowed
/// to the container: its size, its members and what is added to it.
#[test]
fn unions_of_nullable_containers() -> TestResult {
    verified_program("unions_of_nullable_containers", &[]).map(drop)
}

/// The same unions held by parameters, class fields and record values.
#[test]
fn unions_of_nullable_containers_held() -> TestResult {
    verified_program("unions_of_nullable_containers_held", &[]).map(drop)
}

/// The same unions as the result of a generic call (`Set<T> | T`), and with
/// `any` members.
#[test]
fn generic_unions_of_nullable_containers() -> TestResult {
    verified_program("generic_unions_of_nullable_containers", &[]).map(drop)
}
