//! Values that a program writes through a name without a type (`any`).

use crate::common::TestResult;
use crate::{verify_decided_difference, verify_node_parity};

/// Rule (#706): a property holds what was written to it through `any`, though its type
/// is another. A use that takes any value reads that value.
///
/// Behaviour, against Node, by a name and by a computed key: a wrong value in a record,
/// in a nested one, seen through a second name, in a property that may be `undefined`,
/// in an instance of a class and of its subclass; and the right value written over a
/// wrong one, by an untyped name and by a typed one.
#[test]
fn a_property_holds_what_any_wrote() -> TestResult {
    verify_node_parity("written_through_any")?;
    verify_node_parity("written_through_any_class")
}

/// Rule (#706): each way in which an object has a name without a type beside that of a
/// record.
///
/// Behaviour, against Node, a record type of its own for each: the value it was read
/// from, what `JSON.parse` made, a type parameter, a second and a third record type,
/// another object, a method and a function at other parameter types, a list, a map, a
/// closure, a generator, `Object.assign` and a pair the other way round.
#[test]
fn a_record_is_written_through_each_of_its_names() -> TestResult {
    verify_node_parity("untyped_names")?;
    verify_node_parity("written_through_any_awaited")
}

/// Rule (#706): a use that needs the declared type throws a `TypeError`, which a `try`
/// catches.
///
/// Decided on 24 December: Node computes `NaN` from a text where a number is
/// multiplied; the program throws there.
#[test]
fn a_use_of_the_declared_type_throws_after_any_wrote() -> TestResult {
    verify_decided_difference("written_through_any_throws")
}

/// Rule (#706): a part of such a record that is moved out at its last read, given back
/// by a function, or looked at in place is asked for a kept value first.
///
/// The same decided difference: Node goes on with the wrong value, or fails where it
/// calls a method that the value does not have; the program throws at the read.
#[test]
fn a_part_of_a_record_is_not_taken_past_a_kept_value() -> TestResult {
    verify_decided_difference("marked_parts")
}

/// Rule (#706): the same for a property of a generic class whose object is held at
/// other type arguments. What was looked at in place there was dereferenced as the guard
/// that only a view answers, and the crate did not compile.
#[test]
fn a_property_of_a_generic_class_is_looked_at_after_any_wrote() -> TestResult {
    verify_node_parity("marked_generic_class")
}

/// Rule (#706): the same for a generic class that no class extends, and for a property
/// whose type is a parameter: a text in a `V` that is `number` was read as `NaN`. A view
/// of the object at other type arguments writes and reads what the object keeps.
#[test]
fn a_generic_class_without_subclasses_keeps_what_any_wrote() -> TestResult {
    verify_node_parity("marked_class_without_subclass")
}

/// Rule (#706): a key no type of an instance declares is asked of the object, a literal
/// one too, and one that only a subclass declares of its class.
#[test]
fn a_known_key_is_asked_of_the_instance() -> TestResult {
    verify_node_parity("key_asked_of_an_instance")
}

/// Rule (#706): a `switch` compares strictly, so it takes any value a property holds,
/// where it threw the `TypeError` of a use that needs the declared type.
#[test]
fn a_switch_takes_whatever_a_property_holds() -> TestResult {
    verify_node_parity("switch_on_a_kept_value")
}

/// Rule (#706): an object that was stored as a dictionary, and is then read as a
/// record, is one object for both, whatever either is given.
///
/// Behaviour, against Node: a property the record does not declare, one written, one
/// deleted, and one of another type, through the untyped name and through the record.
/// An object with a getter stays the one that runs it.
#[test]
fn a_dictionary_that_becomes_a_record_is_one_object() -> TestResult {
    verify_node_parity("dictionary_becomes_record")?;
    verify_node_parity("written_before_the_record")
}

/// Rule (#706): a record out of `JSON.parse` that nothing writes through `any` is plain,
/// beside one that something does.
#[test]
fn a_parsed_record_that_nobody_writes_is_plain() -> TestResult {
    verify_node_parity("parsed_apart")
}

/// Rule (#706): a write whose value has no known type, and a removal, may leave a
/// property without a value of its type.
///
/// Behaviour, against Node: `Object.assign` from `JSON.parse` and `delete` through
/// `any`, of a required and an optional property, and one given back at its own type.
#[test]
fn a_property_holds_what_assign_and_delete_left() -> TestResult {
    verify_node_parity("assigned_through_any")
}

/// Rule: a record the program shares is one object also where it is read from a value
/// of the runtime.
///
/// Behaviour, against Node: a `Response` read as a `ResponseInit` that is compared by
/// identity, given to another `Response`, and written through `any`.
#[test]
fn a_shared_record_is_read_from_a_response() -> TestResult {
    verify_node_parity("response_as_shared_init")
}
