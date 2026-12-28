//! The object types that ask for no member: `{}`, `Object`, an interface without
//! members, and `object`.
//!
//! `{}` and `Object` are the types of every value but `null` and `undefined`, a
//! number and a function among them. `object` is that of what is no primitive.

use crate::common::TestResult;
use crate::{verify_node_parity, verify_node_parity_with};

/// Behaviour, against Node, for a value of each kind in a slot of type `{}`: read
/// for its keys, printed, tested, and used again at its own type.
#[test]
fn a_value_seen_as_an_empty_type_is_used_as_it_is() -> TestResult {
    verify_node_parity("open_type_uses")
}

/// Behaviour, against Node, for a record handed to a slot of type `{}`: it is the
/// same object, and a write through either name is seen through the other.
#[test]
fn an_object_seen_as_an_empty_type_is_the_same_object() -> TestResult {
    verify_node_parity("open_type_identity")
}

/// Behaviour, against Node, for `T extends {}`, `P = {}`, `T & {}` and a class or a
/// record that takes one: the type argument stays what it is.
#[test]
fn an_empty_bound_or_default_asks_nothing_of_a_type_argument() -> TestResult {
    verify_node_parity("open_type_parameters")
}

/// Behaviour, against Node, for a field, an element, an entry, a result, a promise
/// and an argument of type `{}`, by an alias or by an interface without members. An
/// interface that another declaration adds a member to keeps it.
#[test]
fn every_slot_of_an_empty_type_holds_any_value() -> TestResult {
    verify_node_parity("open_type_slots")
}

/// Behaviour, against Node, for `{}` written as a value, beside the type.
#[test]
fn an_empty_object_literal_is_a_record_of_its_own() -> TestResult {
    verify_node_parity("open_type_literals")
}

/// Behaviour, against Node, for `object` and `Object`.
#[test]
fn object_holds_no_primitive_and_its_wrapper_type_does() -> TestResult {
    verify_node_parity("open_type_objects")
}

/// Behaviour, against Node, for an interface without members that shares its name
/// with one that has some, or with a class, in either order and across modules.
#[test]
fn an_empty_declaration_takes_nothing_from_another_of_its_name() -> TestResult {
    verify_node_parity_with("open_type_merges", &["open_type_merged.ts"])
}
