//! Records given to code that sees what they hold as an untyped value.

use crate::common::{TestResult, ensure};
use crate::{generated_program, verified_program};

/// Rule: a record given to a function whose type parameters are erased is seen in place,
/// with the untyped value where the function has its parameter.
///
/// Behaviour, against Node: a missing element is stored in a record, in the records of a
/// list, in a list member and in optional members. The caller reads it back tested, printed,
/// as JSON, and as an operand that throws inside and outside a `try`.
#[test]
fn a_record_given_to_an_erased_function_is_the_callers() -> TestResult {
    verified_program("record_given_to_an_erased_function", &[]).map(drop)
}

/// Rule: a typed slot that cannot hold `undefined` keeps what is written to it aside.
///
/// Behaviour, against Node: through a view at `unknown`, a function replaces a list, shares
/// one list between two members, and writes `undefined` where a record, a union or a list was.
#[test]
fn undefined_is_written_through_an_unknown_view() -> TestResult {
    verified_program("undefined_written_through_an_unknown_view", &[]).map(drop)
}

/// Rule: a function given an element cannot fill the list it was read from.
///
/// Behaviour, against Node: an element, a missing one included, is given to a function that
/// takes any value, and a row to one that fills it.
///
/// Types: `indexOf` keeps its parameter, as nothing it calls can leave a missing element in
/// its list.
#[test]
fn an_element_given_alone_costs_no_parameter() -> TestResult {
    let program = verified_program("element_given_without_its_list", &[])?;
    ensure(
        program.contains("fn index_of<T: "),
        format!("`indexOf` is not generic in:\n{program}"),
    )
}

/// Rule: the records in a list of a record given to an erased function are the caller's.
///
/// Behaviour, against Node: the function writes to an item and puts it in another property.
#[test]
fn records_in_a_list_of_a_given_record_are_the_callers() -> TestResult {
    verified_program("records_in_a_list_of_a_given_record", &[]).map(drop)
}

/// Rule: a record that holds others in a map is not wrapped for an erased function: the
/// function would write to copies of them.
///
/// Such a call does not compile yet, so there is no output to compare. A program that
/// printed the old values would be worse.
#[test]
fn records_in_a_map_are_not_copied_without_a_word() -> TestResult {
    let program = generated_program("records_in_a_map_of_a_given_record")?;
    ensure(
        program.contains("reset(&page,")
            && !program.contains("Page::<SmeltUnknown>::smelt_retarget"),
        format!("the page is not given as it is in:\n{program}"),
    )
}

/// Rule: an object of a generic class given to a function whose type parameters are erased
/// is the caller's, as a record is, and so is a list of objects or of records.
///
/// Behaviour, against Node: the function writes properties, calls methods and a callback,
/// compares objects, walks a chain of them, adds to a list and stores a missing element,
/// itself and through a method.
#[test]
fn an_object_given_to_an_erased_function_is_the_callers() -> TestResult {
    verified_program("object_given_to_an_erased_function", &[]).map(drop)
}

/// Rule: a container held by an object, or of objects, seen at `unknown` is that container.
///
/// Behaviour, against Node: a function adds to a map, a set and two lists.
#[test]
fn containers_are_written_through_an_unknown_view() -> TestResult {
    verified_program("containers_written_through_an_unknown_view", &[]).map(drop)
}

/// An object that an erased function only reads is the caller's: a change that the
/// program makes meanwhile is seen.
#[test]
fn a_class_only_read_at_an_erased_parameter_is_the_callers() -> TestResult {
    verified_program("class_only_read_at_an_erased_parameter", &[]).map(drop)
}

/// A missing element that an erased function stores in an object is missing for the
/// caller, whether it assigns the property or a method does.
#[test]
fn a_missing_element_is_stored_at_an_erased_parameter() -> TestResult {
    verified_program("missing_element_stored_at_an_erased_parameter", &[]).map(drop)
}
