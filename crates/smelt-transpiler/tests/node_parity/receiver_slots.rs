//! Functions with a `this` parameter in the slots of objects and classes.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A literal's method with a `this` parameter, its own or its slot's, runs on
/// what its call names; one without keeps the object it is written in.
#[test]
fn a_literal_method_with_a_receiver_takes_it_from_its_call() -> TestResult {
    verify_node_parity("literal_methods_on_their_receiver")
}

/// The same through `call` and `apply` on slots declared with type parameters,
/// and a record such a method writes to is the one the program reads.
#[test]
fn a_literal_method_runs_on_the_receiver_of_a_generic_slot() -> TestResult {
    verify_node_parity("literal_methods_in_generic_slots")
}

/// A function in an optional field runs on the instance it is called on, inside
/// and outside the class.
#[test]
fn a_function_in_an_optional_field_takes_its_receiver() -> TestResult {
    verify_node_parity("typed_receiver_slots")
}

/// A function stored in a base class runs on the subclass instance that calls it,
/// and an abstract method called on `this` is no stored function.
#[test]
fn a_function_stored_in_a_base_class_takes_its_receiver() -> TestResult {
    verify_node_parity("inherited_receiver_slots")
}

/// A static declared without a value holds a wrapped method, called on the
/// instance.
#[test]
fn a_function_in_an_unset_static_takes_its_receiver() -> TestResult {
    verify_node_parity("wrapped_method_slots")
}

/// A `function` in a static member has its own `this`, not the class.
#[test]
fn a_function_in_a_static_member_has_its_own_this() -> TestResult {
    verify_node_parity("functions_in_static_members")
}
