//! A `str` slot that holds a member of a `StrEnum`, and a `float` slot that holds an
//! `int`.
//!
//! The object stays what it was where the program asks for its class. On main the slot
//! held the text or the `float` alone, and `isinstance(color, Color)` answered
//! `False`. So do the items of a container, in every place the container goes to
//! (`smelt_codegen_rust::parted_classes`).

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
        program.contains("fn shout(name: &String) -> String"),
        "a slot that nothing asks about no longer holds the text",
    )
}

/// Behaviour, against `CPython`: a member in a list, a set, a dictionary, a tuple and a
/// `deque`, in containers inside others, and in those that no annotation declares.
#[test]
fn members_in_containers() -> TestResult {
    verified_program("enum_member_in_a_container")?;
    verified_program("enum_members_in_every_container")?;
    verified_program("enum_members_as_keys")?;
    verified_program("enum_members_shown_as_items")?;
    verified_program("enum_members_in_inferred_attributes").map(drop)
}

/// Behaviour, against `CPython`: a container that goes on to another name, a field, a
/// function, a closure, a table, a slice, an unpacking or an `Any` is still one
/// container, and what is put in it at one place is there at the others.
///
/// Planted defects (2026-12-30, each restored after):
/// 1. no check that the two ends of a flow agree: both `behind_an_alias_and_any` and
///    `behind_an_iterated_alias` lose writes; 2. an iterator not compared by its items:
///    `behind_an_iterated_alias`; 3. what goes into an `Any` not paired with what is read
///    out of one: `behind_an_alias_and_any`; 4. no shared links between names: seven of
///    these fixtures; 5. a just-made container compared as a whole: three; 6. a container
///    made without a declaration not an origin: two; 7. a slice one level too deep:
///    `changed_lists`; 8. fields of a record without `__init__` not items: the named tuple
///    and shown record fixtures; 9. an `Any` read from a global not paired:
///    `behind_an_alias_and_any`; 10. what is put in a container not followed back to its
///    other names: `put_in_by_others`.
#[test]
fn one_container_in_many_places() -> TestResult {
    verified_program("enum_members_in_a_list_of_two_names")?;
    verified_program("enum_members_put_in_by_others")?;
    verified_program("enum_members_in_lists_passed_on")?;
    verified_program("enum_members_in_groups_of_lists")?;
    verified_program("enum_members_in_lists_of_objects")?;
    verified_program("enum_members_in_lists_read_as_any")?;
    verified_program("enum_members_in_changed_lists").map(drop)
}

/// Behaviour, against `CPython`: containers given through functions held by others, and
/// through functions and classes with type parameters.
#[test]
fn containers_through_calls() -> TestResult {
    verified_program("enum_members_in_lists_behind_callables")?;
    verified_program("enum_members_in_generic_containers").map(drop)
}

/// Behaviour, against `CPython`: the text of a dataclass and of a `NamedTuple` whose
/// fields hold a member, and names that an unpacking makes.
#[test]
fn members_in_records_and_unpacked_names() -> TestResult {
    verified_program("enum_members_in_shown_records")?;
    verified_program("enum_members_in_named_tuples")?;
    verified_program("enum_members_in_unpacked_names").map(drop)
}

/// Behaviour, against `CPython`: a key of a `TypedDict`, declared by a class, one below it
/// or a call, keeps the member, as does a list it holds under another name too.
#[test]
fn members_under_typed_dict_keys() -> TestResult {
    verified_program("enum_members_in_typed_dicts")?;
    verified_program("enum_members_under_typed_dict_keys").map(drop)
}

/// Behaviour, against `CPython`: a member given to a `str` parameter that is put in a
/// container, and one appended by a name that is an `Any`. Two types in one quoted
/// annotation each keep only the classes made of them. A generator that yields from a
/// container answers its items.
///
/// Type preservation: two values that `print` shows are not one, so a class asked of the
/// first says nothing of the second.
#[test]
fn members_put_in_by_parameters() -> TestResult {
    let given = verified_program("enum_members_given_to_parameters")?;
    ensure(
        !given.contains("M2("),
        "a quoted `str` keeps the `int` of the `float` beside it",
    )?;
    let program = verified_program("numeric_unions")?;
    ensure(
        program.contains("let mut total: f64"),
        "a number nothing asks about no longer is a `f64`",
    )
}

/// Behaviour, against `CPython`: a type alias in each of its spellings, of a text, a
/// container, a union and a `Callable`, keeps what the places that name it keep.
#[test]
fn members_behind_aliases() -> TestResult {
    verified_program("enum_members_in_aliases")?;
    verified_program("enum_members_behind_an_alias")?;
    verified_program("enum_members_behind_an_alias_and_any")?;
    verified_program("enum_members_behind_an_iterated_alias").map(drop)
}

/// The recorded limit: a container that a generic class or protocol holds, or that is
/// unpacked, keeps the text. It is one container for all its names, so what is put in it
/// at one is there at the others.
///
/// Planted defects (2026-12-30, each restored after):
/// 1. a field read has its declared type, `list[T]`, not that of the instance:
///    `read_from_a_generic_field`, `in_a_generic_base`, `behind_a_generic_protocol`,
///    `in_a_generic_dictionary`; 2. the same for a field that is stored to:
///    `stored_in_a_generic_field`; 3. the arguments a class gives its base not used:
///    `in_a_generic_base`; 4. two types compared as wholes, not place by place:
///    `in_a_generic_dictionary`; 5. what an operation answers not compared with where it
///    goes: `unpacked_from_a_generic_field`.
#[test]
fn a_container_in_a_generic_class_keeps_the_text() -> TestResult {
    verified_difference("enum_members_read_from_a_generic_field")?;
    verified_difference("enum_members_stored_in_a_generic_field")?;
    verified_difference("enum_members_in_a_generic_base")?;
    verified_difference("enum_members_behind_a_generic_protocol")?;
    verified_difference("enum_members_unpacked_from_a_generic_field")?;
    verified_difference("enum_members_in_a_generic_dictionary").map(drop)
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
        program.contains("fn doubled(value: &SmeltPyInt) -> SmeltPyInt"),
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
