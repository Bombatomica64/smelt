//! Generic functions and methods whose `T` holds a `null`: the caller tells the
//! body which absent value its `None` is (`emitter::absence_policy`).

use crate::common::{TestResult, ensure, ensure_eq, generated_fn};
use crate::verified_program;

/// The lines of `source` declaring the function `name`.
fn declarations<'s>(source: &'s str, name: &str) -> Vec<&'s str> {
    let opening = format!("fn {name}<");
    source
        .lines()
        .filter(|line| line.contains(&opening))
        .collect()
}

#[test]
fn a_generic_function_tells_null_from_undefined() -> TestResult {
    let program = verified_program("null_type_argument", &[])?;
    // The value keeps its one layer, and the caller names the absent value.
    ensure(
        program.contains("typed::<_, SmeltNullAbsence<SmeltOwnAbsence>>(n.clone())")
            && program.contains("typed::<_, SmeltOwnAbsence>(u.clone())"),
        "a call does not say which absent value its argument is",
    )?;
    // One type parameter for each `T`, on the functions that ask.
    let declared = declarations(&program, "typed");
    ensure_eq(&declared.len(), &1, "declarations of `typed`")?;
    ensure(
        declared
            .iter()
            .all(|line| line.contains("SmeltAbsenceT: SmeltAbsence<T>>(value: T)")),
        "`typed` does not take its `T` at its own type with a policy",
    )
}

#[test]
fn a_forwarding_call_hands_the_absent_value_on() -> TestResult {
    let program = verified_program("null_type_argument_forwarded", &[])?;
    ensure(
        program.contains("typed::<_, SmeltAbsenceT>(value)")
            && program.contains("typed::<_, SmeltUndefinedAbsence<SmeltAbsenceT>>("),
        "a generic function does not hand its policy on",
    )
}

#[test]
fn callbacks_leave_the_observed_value_generic() -> TestResult {
    let program = verified_program("null_type_argument_callback", &[])?;
    // `firstOf` only moves its `T`: it declares nothing more.
    ensure(
        declarations(&program, "first_of")
            .iter()
            .all(|line| !line.contains("Absence")),
        "a function that only moves its `T` was given a policy",
    )
}

#[test]
fn optional_callbacks_answer_as_node() -> TestResult {
    verified_program("null_type_argument_optional_callback", &[]).map(drop)
}

#[test]
fn every_operation_reads_the_callers_absent_value() -> TestResult {
    verified_program("null_type_argument_operations", &[]).map(drop)
}

#[test]
fn methods_read_the_callers_absent_value() -> TestResult {
    verified_program("null_type_argument_methods", &[]).map(drop)
}

#[test]
fn overrides_share_the_policies_of_the_method_they_override() -> TestResult {
    verified_program("null_type_argument_overrides", &[]).map(drop)
}

#[test]
fn a_generic_function_read_as_a_value_keeps_the_absent_value() -> TestResult {
    verified_program("null_type_argument_values", &[]).map(drop)
}

#[test]
fn a_union_constructor_parameter_instantiates_its_class() -> TestResult {
    let program = verified_program("generic_constructor_union_parameter", &[])?;
    ensure(
        program.contains(": Holder<f64>"),
        "the class is not built at the type its arguments give it",
    )
}

/// Rule: a class parameter no argument of `new` spells is the built
/// instance's, and the argument is converted for that instance.
///
/// Behaviour, against Node: the subclass handed over is the object the instance
/// holds. Type preservation: it enters as a `Parser<f64>`, never erased.
#[test]
fn a_subclass_argument_enters_the_instance_new_builds() -> TestResult {
    let program = verified_program("generic_constructor_subclass_argument", &[])?;
    ensure(
        program.contains("ForwardingParser::new(Parser::<f64>(inner"),
        "the argument is not a `Parser<f64>`",
    )
}

/// `T | null` is an `Option<T>`: a body that answers `null` moves its `T`, and
/// no value of it goes through the erased carrier.
#[test]
fn a_function_that_answers_null_keeps_its_item_type() -> TestResult {
    let program = verified_program("null_from_generic_bodies", &[])?;
    for (name, signature) in [
        ("draw", "(items: &SmeltList<T>) -> Option<T> {"),
        ("find", "(items: &SmeltList<T>, test: &F0) -> Option<T> {"),
        ("either", "(a: Option<T>, b: T) -> T {"),
    ] {
        let declared = declarations(&program, name);
        ensure_eq(&declared.len(), &1, "declarations of one generic function")?;
        ensure(
            declared.iter().all(|line| line.ends_with(signature)),
            format!("`{name}` erases its item: {declared:?}"),
        )?;
    }
    Ok(())
}

#[test]
fn a_method_that_answers_null_keeps_its_item_type() -> TestResult {
    verified_program("null_from_generic_methods", &[]).map(drop)
}

#[test]
fn a_null_result_stays_apart_from_an_absent_item() -> TestResult {
    verified_program("null_beside_absent_items", &[]).map(drop)
}

#[test]
fn a_nullable_parameter_binds_the_type_argument() -> TestResult {
    verified_program("null_type_argument_results", &[]).map(drop)
}

/// Behaviour, against Node: a generic function that may answer `null`, given the
/// union field of a generic record, answers the object the record holds.
///
/// Type preservation: the result is the union, in the enum that stores the field,
/// under one `Option`.
#[test]
fn a_nullable_result_holds_the_union_of_a_generic_record() -> TestResult {
    let program = verified_program("null_beside_a_stored_union", &[])?;
    let main = program.split("\nfn main").nth(1).unwrap_or_default();
    ensure(
        main.contains("let got: Option<SmeltUnion"),
        format!("the result is not the record's union:\n{main}"),
    )
}

/// Behaviour, against Node: `===` on the union field of a generic record that may
/// be absent, equal, unequal and in different arms.
///
/// Type preservation, on the same source: the values are compared arm by arm in
/// the enum that stores the field.
#[test]
fn the_union_of_a_generic_record_is_compared_by_its_arms() -> TestResult {
    let program = verified_program("stored_union_equality", &[])?;
    let same = generated_fn(&program, "same")?;
    ensure(
        same.contains("::M0(smelt_left_value)")
            && same.contains("::M1(smelt_left_value)")
            && !same.contains("into_smelt_unknown"),
        format!("the unions are not compared arm by arm:\n{same}"),
    )
}

/// `=== null` on what an optional property or a dictionary entry of type `T`,
/// `T | string` or `unknown` holds, after and without a test for `undefined`.
#[test]
fn a_null_behind_an_absence_is_null() -> TestResult {
    verified_program("null_behind_type_parameter", &[]).map(drop)
}
