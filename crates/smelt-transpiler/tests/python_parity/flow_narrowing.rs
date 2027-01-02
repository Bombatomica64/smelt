//! What a store, a test, a loop or a `try` proves about a name of an optional or
//! a union type, for the statements after it.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `if x is None: x = []` leaves `x` present, for a
/// local, an attribute and a module variable, and a union is the member stored.
#[test]
fn a_store_proves_what_it_stores() -> TestResult {
    for name in [
        "displays_in_optionals",
        "narrowed_attributes",
        "narrowed_module_variables",
        "optional_given_a_value",
        "unions_given_a_value",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a fact ends at the next store, also one in a
/// loop that runs again, and what every way out of a loop or a `try` proves
/// holds after it.
#[test]
fn a_fact_ends_with_the_next_store() -> TestResult {
    for name in [
        "narrowed_loop_values",
        "narrowing_after_a_loop_or_try",
        "narrowing_in_loops",
        "narrowing_in_try",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: after `if a is None or b is None: return` both
/// are present.
#[test]
fn and_and_or_prove_what_their_operands_do() -> TestResult {
    verified_program("narrowing_by_and_or")?;
    Ok(())
}

/// Behaviour, against `CPython`: a dict or a list held by a narrowed attribute is
/// changed in place, not in a copy.
#[test]
fn a_store_through_a_narrowed_attribute_is_kept() -> TestResult {
    verified_program("stores_through_a_narrowed_attribute")?;
    Ok(())
}

/// Behaviour, against `CPython`: a test of an attribute of a module variable,
/// and a store in it, prove as much as of an attribute of a local, until it is
/// stored again.
#[test]
fn attributes_of_module_variables() -> TestResult {
    verified_program("narrowed_attributes_of_module_variables").map(drop)
}

/// Behaviour, against `CPython`: an attribute or a module variable that a call
/// set to `None` again raises where it is used, and an `except` catches it.
/// Types: a function whose reads no call precedes returns its value alone.
#[test]
fn a_call_may_take_a_fact_back() -> TestResult {
    verified_program("reset_by_a_call")?;
    let program = verified_program("reset_attributes_in_methods")?;
    for signature in [
        "fn compute(&self) -> SmeltPyInt {",
        "fn twice(&self) -> Result<SmeltPyInt, ",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a test of an attribute no longer holds after a
/// method Python calls itself, which may store `None` there: `==`, `hash`,
/// `str`, `len`, `in` and truth, of an instance and of a value of unknown type,
/// `with`, and any of them later in a loop.
#[test]
fn a_special_method_may_take_a_fact_back() -> TestResult {
    verified_program("facts_after_special_methods").map(drop)
}

/// A property, its setter, an operator and a function given to `sorted` or
/// `map` may all store `None` to what a test proved present.
#[test]
fn a_property_may_take_a_fact_back() -> TestResult {
    verified_program("facts_after_properties").map(drop)
}

/// After a call that stored another value, an attribute or a module variable a
/// test narrowed is what it is now to a use that takes any value it may hold.
/// One that needs the class the test found raises.
#[test]
fn attributes_changed_after_a_test() -> TestResult {
    verified_program("attributes_changed_after_a_test").map(drop)
}

/// Behaviour, against `CPython`: `x == None` and `x != None` prove what `is` does.
#[test]
fn none_by_equality() -> TestResult {
    verified_program("none_by_equality").map(drop)
}
