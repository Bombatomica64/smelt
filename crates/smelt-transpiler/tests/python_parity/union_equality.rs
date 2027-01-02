//! `==` of unions, of what holds them, and of the views of a dictionary.
//!
//! A union was compared through an untyped value, where a set and a dictionary are
//! sequences: `{1, "a"} == {"a", 1}` was `False`. It compares the member it holds
//! now. `d.keys()` and `d.items()` were compared as lists.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: sets and dictionaries of a union, filled in one
/// order and in another, in every comparison and set operation.
///
/// Type preservation: nothing is compared as an untyped value.
#[test]
fn containers_of_a_union_in_another_order() -> TestResult {
    let program = verified_program("union_containers_in_another_order")?;
    ensure(
        !program.contains("into_smelt_unknown() == "),
        "a union is compared as an untyped value",
    )
}

/// Behaviour, against `CPython`: unions that hold sets, dictionaries, instances,
/// lists and numbers, compared, searched, counted and removed.
#[test]
fn unions_are_equal_when_what_they_hold_is() -> TestResult {
    verified_program("unions_compared_by_what_they_hold").map(drop)
}

/// Behaviour, against `CPython`: the keys and the items of each kind of mapping,
/// compared with each other, with a set and with a list, and combined.
#[test]
fn dictionary_views_are_sets() -> TestResult {
    verified_program("dict_views_compared_as_sets").map(drop)
}

/// Behaviour, against `CPython`: `==`, `is` and `in` of builtin and user exceptions
/// and of functions, alone, in lists and as members of a union.
#[test]
fn exceptions_and_functions_are_themselves() -> TestResult {
    verified_program("exceptions_compared_by_identity").map(drop)
}

/// Behaviour, against `CPython`: a `nan` held as a union equals itself as an item
/// of a list, set, dictionary or tuple, and equals nothing when compared alone.
#[test]
fn a_nan_in_a_union_equals_itself_inside_a_container() -> TestResult {
    verified_program("nan_held_in_unions").map(drop)
}

/// Behaviour, against `CPython`: `d.values()` equals nothing and is evaluated,
/// keys and items equal sets and not lists, and no view just made is another one.
#[test]
fn dictionary_views_compared_with_other_values() -> TestResult {
    verified_program("dict_views_compared_with_others").map(drop)
}

/// Behaviour, against `CPython`: a union of numbers and texts compares with any of
/// them by the member it holds, an `int` with a `float` exactly.
#[test]
fn unions_of_scalars_compared_with_numbers() -> TestResult {
    verified_program("unions_compared_with_numbers").map(drop)
}

/// Behaviour, against `CPython`: `==` of two objects held at different types, in unions
/// and in lists: of classes with one below both, dataclasses, enums, named tuples and
/// one generic class at two type arguments.
#[test]
fn objects_of_two_types_are_compared_by_their_classes() -> TestResult {
    verified_program("objects_of_two_types_compared").map(drop)
}

/// Behaviour, against `CPython`: a written `__eq__` answers for a value of another type,
/// unless a dataclass below it has its own.
#[test]
fn a_written_equality_answers_for_another_type() -> TestResult {
    verified_program("written_equality_of_two_types").map(drop)
}

/// Behaviour, against `CPython`: two lists, or named tuples, of one union hold objects of
/// two classes, of which one writes an `__eq__` that takes the other for equal.
#[test]
fn the_objects_inside_two_arms_are_compared() -> TestResult {
    verified_program("union_arms_that_hold_objects").map(drop)
}

/// Behaviour, against `CPython`: `index`, `count` and `remove` find a `TypedDict` with the
/// same entries in another order.
#[test]
fn typed_dicts_are_found_in_a_list() -> TestResult {
    verified_program("typed_dicts_found_in_a_list").map(drop)
}

/// Behaviour, against `CPython`: two unions, or lists of them, whose members are classes
/// with one above the other, or dictionaries, sets and tuples of two types.
#[test]
fn members_of_two_unions_are_compared_as_their_objects_say() -> TestResult {
    verified_program("members_of_two_unions_compared").map(drop)
}

/// An object of a wider type is found in a list of the classes below it by identity, in a
/// program where nothing else compares objects.
#[test]
fn object_looked_for_among_classes_below() -> TestResult {
    verified_program("object_looked_for_among_classes_below").map(drop)
}

/// `is` tells two equal instances apart, also of a named tuple and where one is held in
/// an optional or a union.
///
/// Type preservation: the members of two unions are compared at their types.
#[test]
fn objects_told_apart_by_is() -> TestResult {
    let program = verified_program("objects_told_apart_by_is")?;
    ensure(
        !program.contains("into_smelt_unknown"),
        "two members are compared erased",
    )
}

/// `in` compares each item of a tuple by its own type, as items of containers compare.
#[test]
fn items_of_mixed_tuples() -> TestResult {
    verified_program("items_of_mixed_tuples").map(drop)
}

/// Behaviour, against `CPython`: a class that answers for a named tuple or a member of an
/// `IntEnum` is asked by `!=` too, and two values whose `__eq__` both answer
/// `NotImplemented` are equal where they are one object.
#[test]
fn equality_declined_by_both_sides() -> TestResult {
    verified_program("equality_declined_by_both_sides").map(drop)
}

/// Related classes in one union are compared as instances of a class both derive from.
///
/// Type preservation: no value of them is made an untyped one.
#[test]
fn related_classes_in_one_union() -> TestResult {
    let program = verified_program("related_classes_in_one_union")?;
    ensure(
        !program.contains("(Self::M0(smelt_left), Self::M1(smelt_right)) => SmeltPyTyped"),
        "an instance of a class and one of its base are compared untyped",
    )
}

/// An exception equals itself only, beside numbers, texts and other exceptions.
#[test]
fn exceptions_beside_other_values() -> TestResult {
    let program = verified_program("exceptions_beside_other_values")?;
    ensure(
        !program.contains("into_py_value"),
        "a union of exceptions is compared untyped",
    )
}

/// Behaviour, against `CPython`: `==` of two dictionaries asks the value of the one on
/// the left, which need not agree with the other.
#[test]
fn dicts_ask_the_left_value_first() -> TestResult {
    verified_program("dicts_ask_the_left_value_first").map(drop)
}
