//! The functions of `Reflect`, and writes of keys a record does not declare.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A property is read, written, tested and deleted by any key.
#[test]
fn reflect_reads_and_writes_any_property() -> TestResult {
    verify_node_parity("reflect_property_access")
}

/// The receiver is `this` of an accessor and takes a stored value.
#[test]
fn reflect_hands_on_its_receiver() -> TestResult {
    verify_node_parity("reflect_receivers")
}

/// A proxy trap forwards with `Reflect`.
#[test]
fn reflect_forwards_inside_a_trap() -> TestResult {
    verify_node_parity("reflect_in_traps")
}

/// An operand is read before a later one changes it.
#[test]
fn reflect_changes_what_is_read_after_it() -> TestResult {
    verify_node_parity("reflect_effect_order")?;
    verify_node_parity("reflect_field_order")
}

/// A key the record does not declare becomes a property of the object.
#[test]
fn a_keyed_write_adds_an_undeclared_property() -> TestResult {
    verify_node_parity("undeclared_key_writes")
}

/// A hidden property is there for a read and for no enumeration.
#[test]
fn a_property_can_be_hidden() -> TestResult {
    verify_node_parity("hidden_properties")
}

/// The view a typed value is seen through hides it too.
#[test]
fn a_typed_value_hides_a_property() -> TestResult {
    verify_node_parity("hidden_record_properties")
}

/// A copy takes the enumerable properties only.
#[test]
fn a_copy_leaves_hidden_properties() -> TestResult {
    verify_node_parity("hidden_property_copies")
}

/// Accessors, read-only values and refusals.
#[test]
fn a_descriptor_says_what_a_property_allows() -> TestResult {
    verify_node_parity("property_descriptors")
}

/// The properties of a list, a function and a string.
#[test]
fn every_object_has_descriptors() -> TestResult {
    verify_node_parity("descriptors_of_other_objects")
}

/// Text, numbers and symbols name a defined property.
#[test]
fn a_descriptor_takes_any_property_key() -> TestResult {
    verify_node_parity("descriptor_keys")
}

/// A generic object seen at wider type arguments keeps and loses its optional
/// properties as the one object it is.
#[test]
fn a_removed_property_is_gone_from_every_view() -> TestResult {
    verify_node_parity("removed_widened_properties")?;
    verify_node_parity("removed_widened_property_kinds")
}

/// `delete` of a property that stays (a character, the `length` of a list, one a proxy
/// keeps) throws, and `Reflect.deleteProperty` of it answers `false`.
#[test]
fn deleting_a_property_that_stays_throws() -> TestResult {
    verify_node_parity("deleted_properties_that_stay")
}

/// A file without an `import` or an `export` is a script: only its class bodies and
/// its `"use strict"` functions are strict.
#[test]
fn a_script_deletes_strictly_where_it_says_so() -> TestResult {
    verify_node_parity("strict_code_of_a_script")
}
