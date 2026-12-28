//! A member of an `IntEnum`, or of an `(int, Enum)`, in a slot declared `int`.
//!
//! The member is an `int`, so the slot takes it, and it is still that object:
//! its number adds, compares and is a key, while `repr`, `is`, `type` and
//! `isinstance` see the member. On main the slot kept only the number.

use super::class_methods_across_modules::verified_modules;
use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a parameter, a variable, a key and an item
/// declared `int`, given a member of each kind of enum or a plain number, in every
/// operator, text and conversion of an `int`, and compared with `is`.
///
/// Type preservation: the parameter stays an `int`.
#[test]
fn a_member_in_an_int_slot() -> TestResult {
    let program = verified_program("members_in_int_slots")?;
    ensure(
        program.contains("fn show(n: SmeltPyInt)") && program.contains("fn same(n: SmeltPyInt)"),
        "a parameter given a member lost its type",
    )?;
    verified_program("number_slots_that_are_asked").map(drop)
}

/// Behaviour, against `CPython`: an `int` that is a member goes into a slot for
/// `Level | int` as the member.
#[test]
fn a_member_beside_an_int() -> TestResult {
    verified_program("members_beside_ints_in_unions").map(drop)
}

/// Behaviour, against `CPython`: members among the `int`s of lists, dictionaries,
/// sets, tuples and containers inside them, of a list made from members, and in the
/// fields, class attributes and results of a class.
#[test]
fn members_in_containers_of_ints() -> TestResult {
    verified_program("members_in_int_containers")?;
    verified_program("members_in_new_int_containers")?;
    verified_program("members_in_int_attributes")?;
    verified_program("enum_members_in_containers").map(drop)
}

/// Behaviour, against `CPython`: a function that answers a member called where one
/// answering an `int` is declared, by itself and in a dictionary or a tuple, and
/// members given to functions of the library.
#[test]
fn members_through_callables() -> TestResult {
    verified_program("enum_members_through_callbacks")?;
    verified_program("enum_members_given_to_the_library").map(drop)
}

/// The program has an `IntEnum`, and none of its members goes where an `int` is
/// declared: its `int` has no case for one.
#[test]
fn an_int_that_holds_no_member() -> TestResult {
    let program = verified_program("str_enum_members_as_text")?;
    ensure(
        !program.contains("SmeltPyIntMember"),
        "an `int` that no member reaches has the case for one",
    )
}

/// Behaviour, against `CPython`: programs where a member becomes an `int` in one
/// place only, as an item of a new list or as the result of a function called
/// through a `Callable`. No slot says so by itself.
#[test]
fn members_that_reach_an_int_as_a_part() -> TestResult {
    verified_program("members_only_in_a_new_list")?;
    verified_program("members_only_through_a_callable").map(drop)
}

/// Behaviour, against `CPython`: a member put into an `Any`, and in a list there, is
/// that member again where an `int` is read out of it.
#[test]
fn members_read_from_any() -> TestResult {
    verified_program("members_read_from_any").map(drop)
}

/// Behaviour, against `CPython`: a list of `int`s with members kept by a class of
/// another module is the same list, and its items are the same members.
#[test]
fn members_kept_by_another_module() -> TestResult {
    verified_modules("int_members_across_modules")
}

/// Behaviour, against `CPython`: a literal `case` takes every value that equals it,
/// an `int` that holds a member of an `Enum` or a `bool` among them, for a subject
/// of any type, with alternatives, guards and class patterns.
///
/// Requirement: an `int` is matched by its number, never by the arm it is stored as.
#[test]
fn literal_cases_take_equal_values() -> TestResult {
    let program = verified_program("literal_cases_match_by_value")?;
    assert!(
        program.contains(".as_small() {") && !program.contains("SmeltPyInt::Small(1) =>"),
        "an int is matched by its number"
    );
    Ok(())
}
