//! What a union still holds after tests and casts, against the arm TypeScript names.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_decided_difference, verify_node_parity};

/// After a failed `Array.isArray(path)`, `path?.valueOf()` and `String(path)` were
/// read as the list TypeScript names there, though `null` and `undefined` are left.
/// The test itself looks at the union, not at a list made of it first.
#[test]
fn a_failed_test_leaves_the_whole_value() -> TestResult {
    let program = verified_program("rest_after_failed_tests", &[])?;
    ensure(
        program.contains(
            "smelt_value.as_ref().is_some_and(|smelt_value| matches!(smelt_value, SmeltUnion",
        ),
        "`Array.isArray(path)` read `path` at its list arm",
    )
}

/// A `Record<string, string>` was paired with a `Record<string, string[]>`. They
/// share the empty record only, and one object fills either.
#[test]
fn records_of_different_values_are_different_arms() -> TestResult {
    verify_node_parity("records_of_one_object")
}

/// `String(path)` of a union with a list arm went through the erased value; the
/// `match` that replaces it spells every arm, each absence and each list element.
#[test]
fn a_union_spells_the_arm_it_holds() -> TestResult {
    verify_node_parity("typed_texts_of_unions")
}

/// A call replaces a property after its test. `String` and `Object.is` ask nothing
/// of the type TypeScript still names, so they see the new value; and `Object.is` of two types that share no value compiles.
#[test]
fn a_replaced_value_answers_for_itself() -> TestResult {
    verify_node_parity("values_replaced_after_tests")
}

/// `valueOf()` asks an object for its member, so a list replaced by an object
/// with one of its own throws the `TypeError` of a value of another arm.
#[test]
fn value_of_needs_the_tested_type() -> TestResult {
    verify_decided_difference("value_of_a_replaced_list")
}
