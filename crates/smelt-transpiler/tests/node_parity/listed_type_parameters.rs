//! Function types that declare type parameters of their own (`<V>(value: V) => V`).

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: a parameter a signature declares is no parameter of the code around it.
///
/// Behaviour, against Node: an arrow, a parameter of such a type and an arrow that
/// uses the name of an outer parameter hand back the item they were given, and a
/// missing one as missing.
#[test]
fn a_signature_has_parameters_of_its_own() -> TestResult {
    for name in ["own_arrow", "own_given", "own_shadow"] {
        verified_program(name, &[])?;
    }
    Ok(())
}

/// Rule: an item read past the end, given to a call as it is read, may be in every
/// container given with it.
///
/// Behaviour, against Node: a closure, a function and a method put it in a list, and
/// the list answers it as missing.
#[test]
fn a_missing_item_is_put_in_a_list_by_a_call() -> TestResult {
    for name in ["own_listed", "own_given_on"] {
        verified_program(name, &[])?;
    }
    Ok(())
}

/// Rule: one signature is one type, whoever writes it.
///
/// Behaviour, against Node: a function item, a method and an arrow given where such a
/// type is expected are the same functions there.
/// Shape: a record that holds such a function is built as its own type, so nothing
/// takes it for a value of any type and it stays a plain struct. A generic function
/// given at a generic signature takes what the closure there is given, unconverted.
#[test]
fn one_signature_is_one_type() -> TestResult {
    for name in ["own_methods", "own_returned"] {
        verified_program(name, &[])?;
    }
    let program = verified_program("own_items", &[])?;
    ensure(
        program.contains("= pairs(closure_arg_0, closure_arg_1.clone());"),
        format!("a function is given something else than its closure is in:\n{program}"),
    )?;
    let program = verified_program("own_results", &[])?;
    ensure(
        !program.contains("smelt_origin()"),
        format!("a record is rebuilt from a value of any type in:\n{program}"),
    )
}

/// Rule: a function value names its parameters alike in its signature and its body,
/// and a constant at a generic signature is a generic function.
///
/// Behaviour, against Node: such values take and answer unions, promises and
/// functions of their parameters.
/// Shape: a union of them has one enum for each order of its parameters, erased and
/// without parameters, and the constant keeps the type of what it is given.
#[test]
fn a_function_value_and_its_body_have_one_type() -> TestResult {
    let program = verified_program("own_unions", &[])?;
    let erased = program.matches("M0(Left<SmeltUnknown>)").count();
    ensure(
        (1..=2).contains(&erased) && !program.contains("M0(Left<T>)"),
        format!("{erased} enums of the erased union in:\n{program}"),
    )?;
    for line in [
        "fn same_value__module_main<T",
        "T = same_value__module_main(",
    ] {
        ensure(
            program.contains(line),
            format!("the constant is not generic, no `{line}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: a value given to a function that is generic itself is one of any type there.
///
/// Behaviour, against Node: values of a literal union, alone, in a list, in an object
/// and as the keys of a map, go through such functions and stay the texts they are.
#[test]
fn literal_unions_go_through_generic_function_values() -> TestResult {
    verified_program("own_kinds", &[]).map(drop)
}
