//! A `str` slot that holds a member of a `StrEnum`, and a `float` slot that holds an
//! `int`.
//!
//! The object stays what it was where the program asks for its class. On main the slot
//! held the text or the `float` alone, and `isinstance(color, Color)` answered
//! `False`. The items of a container keep the text only
//! (`docs/python-differences.md`).

use super::class_methods_across_modules::verified_modules;
use crate::common::{TestResult, ensure};
use crate::{verified_difference, verified_program};

/// Behaviour, against `CPython`: every operator, conversion and format of a number,
/// a text and a float whose slot keeps the member.
#[test]
fn operations_on_a_kept_member() -> TestResult {
    verified_program("enum_member_in_int_slot")?;
    verified_program("enum_member_in_str_slot")?;
    verified_program("int_in_float_slot").map(drop)
}

/// Behaviour, against `CPython`: a slot asked for its class alone, functions held by
/// one variable, and variables of a function and of the module that get a member after
/// a text.
///
/// Type preservation: a slot for a `str` that nothing asks about is a `String`, in a
/// program that has the enum too.
#[test]
fn a_member_in_a_slot_asked_for_its_class() -> TestResult {
    let program = verified_program("enum_member_asked_once")?;
    ensure(
        program.contains("fn shout(name: String) -> String"),
        "a slot that nothing asks about no longer holds the text",
    )
}

/// The recorded limit: a member is its text in a container and through a `Callable`,
/// unless the container is declared with the class.
#[test]
fn a_member_in_a_container_is_its_text() -> TestResult {
    verified_difference("enum_member_in_a_container").map(drop)
}

/// Behaviour, against `CPython`: parameters, defaults, answers, fields, properties,
/// variables, items, tuples, generators and optionals that a member flows into.
///
/// Type preservation: a slot that nothing asks about stays the number.
#[test]
fn slots_a_member_flows_into() -> TestResult {
    verified_program("enum_member_in_every_slot")?;
    let program = verified_program("number_slots_that_are_asked")?;
    ensure(
        program.contains("fn doubled(value: SmeltPyInt) -> SmeltPyInt"),
        "a slot that nothing asks about no longer holds the number",
    )
}

/// Behaviour, against `CPython`: fields a dataclass takes by their place, those of a
/// base, `super().__init__`, and a named tuple.
#[test]
fn members_given_to_constructors() -> TestResult {
    verified_program("enum_members_in_classes").map(drop)
}

/// Behaviour, against `CPython`: a member given to the library, to functions held by
/// variables, fields and containers, and to those `map` and `sorted` call.
#[test]
fn members_through_calls() -> TestResult {
    verified_program("enum_members_given_to_the_library")?;
    verified_program("enum_members_through_callbacks").map(drop)
}

/// Behaviour, against `CPython`: `str`, `repr`, `format` and the methods of `str` on
/// members of a `StrEnum` and an `IntEnum`.
#[test]
fn text_of_members() -> TestResult {
    verified_program("str_enum_members_as_text")?;
    verified_program("enum_members_in_formats").map(drop)
}

/// Behaviour, against `CPython`: two classes `State` nested in classes of another
/// module, and names imported under others.
#[test]
fn members_across_modules() -> TestResult {
    verified_modules("enum_members_across_modules")
}

/// Behaviour, against `CPython`: members that `:=`, a chained assignment or a
/// container filled later holds, and members matched beside sequence patterns.
#[test]
fn members_in_patterns() -> TestResult {
    verified_program("enum_members_in_patterns").map(drop)
}
