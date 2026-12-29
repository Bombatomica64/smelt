//! Arguments of a generic function whose parameter is a union written with the
//! function's own type parameters, and unions told apart by a truthy literal.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity};

/// `set<T>(o: Box<T> | Record<string, T>, next: T)` called with a `Box<number>`
/// writes to the caller's object: `box.v` kept `1` because the call converted it.
///
/// Type preservation, on the same source: the function keeps its `T`, and the
/// calls hand it their objects without erasing them.
#[test]
fn an_argument_enters_its_arm_of_a_generic_union() -> TestResult {
    let program = verified_program("generic_union_arguments", &[])?;
    let set = generated_fn(&program, "set")?;
    ensure(
        set.starts_with("<T") && !set.contains("SmeltUnknown::"),
        format!("`set` keeps its `T`:\n{set}"),
    )?;
    let main = generated_fn(&program, "main")?;
    ensure(
        !main.contains("into_smelt_unknown"),
        format!("the calls hand their objects on:\n{main}"),
    )
}

/// An arm that holds only `undefined` where the others hold a `T`.
#[test]
fn an_arm_without_the_value_reads_as_absent() -> TestResult {
    verify_node_parity("generic_union_absent_arm")
}

/// `if (r.ok)` and `!r.ok` leave the arms whose literal converts to that answer.
#[test]
fn a_truthy_literal_tells_the_arms_apart() -> TestResult {
    verify_node_parity("truthy_discriminants")
}

/// `o instanceof Map`, `Set` and `Array` narrow a union to the container's arm and
/// to the others: `o.v = t` after the test wrote to a converted copy.
#[test]
fn a_container_test_narrows_both_branches() -> TestResult {
    verify_node_parity("container_instance_guards")
}

/// `snl[k]` of a missing key fails `Array.isArray` and stays `undefined`: the
/// checker, which does not list that `undefined`, had it dropped as ruled out.
#[test]
fn a_failed_container_test_keeps_the_absences() -> TestResult {
    verify_node_parity("absences_kept_by_failed_tests")
}

/// A read through a union whose arms store `null` and `undefined` tells which it is.
#[test]
fn a_union_field_keeps_both_absences() -> TestResult {
    verify_node_parity("absent_union_fields")
}

/// A class whose fields and methods spell a union of its own parameter: a
/// constant, a number and a list enter it at the instance's type.
#[test]
fn a_method_argument_enters_the_union_of_its_class() -> TestResult {
    verify_node_parity("class_union_members")
}

/// The `null` of a `T` that is `number | null` stays in the arm of `T` in a
/// `Set<T> | T | undefined`, and `===`, `==`, `??`, `typeof` and a default ask it.
#[test]
fn a_type_parameter_that_is_absent_stays_in_its_arm() -> TestResult {
    verify_node_parity("absent_type_parameter_arms")
}

/// `v === null` asked first: an `undefined` fails it and is still `undefined` after.
#[test]
fn a_failed_null_test_keeps_undefined() -> TestResult {
    verify_node_parity("null_before_undefined")
}
