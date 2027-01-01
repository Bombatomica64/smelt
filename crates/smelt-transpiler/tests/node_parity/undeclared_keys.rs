//! A record read at a key its type does not declare, and a function whose return type is
//! a condition on its type parameter.
//!
//! An object can own more than its type says. `Object.keys(o) as (keyof T)[]` gives
//! those keys too, and there `o[key]` is whatever the object holds.

use crate::common::{TestResult, ensure, some_record_stores};
use crate::{generated_fn, verified_program};

/// Rule: where a record may own an undeclared property, a read at a computed key answers
/// what is there, in plain code and in a function called at the record's type.
///
/// Type preservation: a record that owns only what it declares is read at its own types,
/// and so is a declared property of the other one.
#[test]
fn an_undeclared_key_answers_what_the_object_holds() -> TestResult {
    let program = verified_program("undeclared_keys_of_an_open_record", &[])?;
    ensure(
        some_record_stores(&program, "x: f64,"),
        format!("a declared property lost its type in:\n{program}"),
    )?;
    verified_program("undeclared_keys_in_a_generic_function", &[]).map(drop)
}

/// Rule: `o?.[key]` reads such a record as `o[key]` does, and an absent one is
/// `undefined`.
#[test]
fn an_undeclared_key_of_a_record_that_may_be_absent() -> TestResult {
    verified_program("undeclared_keys_behind_a_test", &[]).map(drop)
}

/// Rule: code that has the object without its type can add a property to it, and then the
/// record is open: directly, in a callback, in the only function that has the object, in
/// an object that holds it, and through a second call. So it is when the callback is
/// itself read off an object, when it is a method, whoever has it, and where the object is
/// caught.
#[test]
fn a_property_added_by_untyped_code_is_read() -> TestResult {
    for name in [
        "added_by_a_function",
        "added_by_a_callback",
        "added_inside_the_caller",
        "added_to_a_held_object",
        "added_through_two_calls",
        "added_by_a_callback_of_an_object",
        "added_by_a_method_of_a_subclass",
        "added_by_a_method_read_as_a_value",
        "added_by_a_method_of_an_untyped_object",
        "added_by_a_method_at_a_computed_key",
        "added_where_it_is_caught",
    ] {
        verified_program(name, &[])?;
    }
    Ok(())
}

/// Type preservation: a copy that got the property leaves the record as it is declared.
#[test]
fn a_property_added_to_a_copy_opens_nothing() -> TestResult {
    let program = verified_program("added_to_a_copy", &[])?;
    let read = generated_fn(&program, "map_values_at_0")?;
    ensure(
        read.contains("dyn Fn(f64"),
        format!("the callback does not take a number in:\n{read}"),
    )
}

/// Rule: a body the checker cannot match with its conditional return type returns what
/// its returned expressions are.
///
/// Type preservation: `words` answers a list of texts, not an untyped value.
#[test]
fn an_open_conditional_return_is_what_the_body_returns() -> TestResult {
    let program = verified_program("open_conditional_returns", &[])?;
    ensure(
        program.contains("fn words(text: &JsString) -> SmeltList<JsString>"),
        format!("`words` does not answer a list of texts in:\n{program}"),
    )
}

/// Rule: a false cast that is only printed, compared or kept in an untyped place never
/// stops the program.
#[test]
fn a_false_cast_is_handed_on() -> TestResult {
    verified_program("false_casts_handed_on", &[]).map(drop)
}

/// A dictionary drawn from a union of dictionaries shows its entries.
#[test]
fn a_union_of_dictionaries_is_printed() -> TestResult {
    verified_program("union_of_dictionaries_printed", &[]).map(drop)
}
