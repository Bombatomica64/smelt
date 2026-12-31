//! Instances of a generic class that the program sees, and writes, at a wider type
//! argument.

use crate::common::TestResult;
use crate::{verify_decided_difference, verify_node_parity};

/// Rule (#706): `Holder<number>` seen as `Holder<unknown>` is one object, so its property
/// holds what is written through the wider type, and a use that takes any value reads it.
///
/// Behaviour, against Node, with no `any`: by an assignment, by a method, in a closure
/// of a method, through a view of a view, into a subclass, into an optional property, in
/// place of a whole list, and into an object that another one holds.
#[test]
fn a_property_holds_what_a_wider_type_wrote() -> TestResult {
    verify_node_parity("written_through_a_wider_instance")
}

/// The same through a type that shares no value with the object's own: only an untyped
/// name can hand the object on as that.
#[test]
fn a_property_holds_what_an_untyped_name_let_in() -> TestResult {
    verify_node_parity("written_through_an_untyped_name")
}

/// Rule: a generic function called at `unknown` with an object made at another type
/// argument sees that object, not one of its own type.
#[test]
fn a_generic_function_writes_a_narrower_object() -> TestResult {
    verify_node_parity("wider_instance_in_a_generic_function")
}

/// Rule: a method called at a wider type argument runs the override of the object's own
/// class, which keeps the value it is given.
///
/// Behaviour, against Node: the override, one a further subclass inherits, a view of a
/// view, a subclass with a type parameter of its own, and `instanceof`.
#[test]
fn an_override_runs_at_a_wider_type() -> TestResult {
    verify_node_parity("overridden_at_a_wider_instance")
}

/// Rule: so it does in a subclass that fixes the type, `class Count extends Holder<number>`.
///
/// Behaviour, against Node: a method with an answer, one a further subclass inherits, two
/// such classes of different types, and a list of several classes.
#[test]
fn an_override_runs_in_a_class_of_one_type() -> TestResult {
    verify_node_parity("overridden_in_a_class_of_one_type")
}

/// Rule: an object that is given a function in place of a method (`loud.set = ...`) calls
/// that one; every other object of the program still runs the method on the view.
///
/// Behaviour, against Node: assigned by the object's own type and by the wider one, beside
/// objects of the same class, and of the class above, that keep theirs.
#[test]
fn an_assigned_method_leaves_the_others_theirs() -> TestResult {
    verify_node_parity("method_assigned_beside_an_override")
}

/// Rule: an inherited override takes the type arguments of the class that inherits it.
#[test]
fn an_inherited_override_takes_its_type_arguments() -> TestResult {
    verify_node_parity("inherited_override_of_a_generic_method")
}

/// Rule: the wider type may be a union, in a program that never says `unknown`.
#[test]
fn a_property_holds_what_a_union_wrote() -> TestResult {
    verify_node_parity("written_through_a_union_instance")
}

/// Rule (Lorenzo, 28 Dec): a use that takes any value sees the other value, and one that
/// needs the type the object was built with throws a `TypeError` that can be caught.
///
/// Behaviour: Node computes `NaN` with the text, and hands it out of a method that
/// answers a number.
#[test]
fn a_foreign_value_throws_where_a_number_is_needed() -> TestResult {
    verify_decided_difference("foreign_value_where_a_number_is_needed")
}

/// Rule: a generic function used as a value writes an object made at any type argument.
#[test]
fn a_function_value_writes_a_narrower_object() -> TestResult {
    verify_node_parity("writer_used_as_a_value")
}

/// Rule: a method read as a value is one that may be called on the object it is read from.
#[test]
fn a_bound_method_writes_through_a_wider_type() -> TestResult {
    verify_node_parity("method_read_through_a_wider_instance")
}

/// Rule: an instance of a generic class is the object an interface shows, whichever type
/// arguments it is held at.
#[test]
fn an_interface_shows_the_instance_itself() -> TestResult {
    verify_node_parity("generic_class_seen_as_an_interface")
}

/// Rule: a getter or method of a generic class answers through an interface; one whose
/// type names the class's parameter is asked in place only where the interface says
/// `unknown`.
#[test]
fn an_interface_runs_the_code_of_a_generic_class() -> TestResult {
    verify_node_parity("generic_class_code_seen_as_an_interface")
}
