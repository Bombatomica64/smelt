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
/// takes it for a value of any type and it stays a plain struct.
#[test]
fn one_signature_is_one_type() -> TestResult {
    for name in ["own_items", "own_methods", "own_returned", "own_unions"] {
        verified_program(name, &[])?;
    }
    let program = verified_program("own_results", &[])?;
    ensure(
        !program.contains("smelt_origin()"),
        format!("a record is rebuilt from a value of any type in:\n{program}"),
    )
}
