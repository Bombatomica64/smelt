//! Classes that extend `Map` or `Set`, and classes and generic functions that
//! hold one.

use crate::common::TestResult;
use crate::{verified_program, verify_node_parity};

/// A class extending `Map` or `Set`: inherited, added and overridden members,
/// constructor entries, a generic subclass and a subclass of a subclass.
#[test]
fn a_class_extends_a_container() -> TestResult {
    verify_node_parity("container_classes")
}

/// Such an instance printed, tested, erased, and passed where the built-in
/// container is asked for.
#[test]
fn an_instance_is_the_container_it_extends() -> TestResult {
    verify_node_parity("container_class_views")
}

/// The same forwarding written by hand over a private `Map` and `Set`.
#[test]
fn a_class_forwards_to_the_container_it_holds() -> TestResult {
    verify_node_parity("classes_over_a_container")
}

/// A generic function reads and writes a map it is given, or a class or
/// interface that holds one.
#[test]
fn a_generic_function_keys_a_map_it_is_given() -> TestResult {
    verify_node_parity("generic_map_parameters")
}

/// A `Set<T>` and the `Set<string>` it is an instance of are one object.
#[test]
fn a_set_of_a_type_parameter_is_the_callers() -> TestResult {
    verify_node_parity("sets_of_a_type_parameter")
}

/// `add` and `delete` on a set in a field, a record or a map entry.
#[test]
fn a_set_in_a_field_is_written_in_place() -> TestResult {
    verify_node_parity("sets_in_fields")
}

/// A loop over, or a call of, a value tested against both absences.
#[test]
fn a_value_tested_against_both_absences_is_present() -> TestResult {
    verify_node_parity("loops_over_optional_iterables")
}

/// A method of a generic class calls or keeps the callback it is given.
#[test]
fn a_generic_class_takes_a_callback_of_its_parameter() -> TestResult {
    verify_node_parity("callbacks_of_generic_classes")
}

/// Such a class in a program first planned without the erased runtime, whose
/// plan differs once the runtime is there: the emission asserted that it does
/// not, and panicked.
#[test]
fn a_program_that_needs_the_erased_runtime_is_planned_again() -> TestResult {
    verify_node_parity("callbacks_planned_with_the_erased_runtime")
}

/// `new R()` with nothing to infer the parameters of a `Map` or `Set` subclass.
#[test]
fn a_container_subclass_is_built_without_arguments() -> TestResult {
    verify_node_parity("container_subclass_without_arguments")
}

/// An object held by its own set or map, and a set field seen untyped.
#[test]
fn an_object_joins_the_set_it_holds() -> TestResult {
    verify_node_parity("sets_of_objects")
}

/// The same instances walked, called and tested with `instanceof` as `any`, and
/// listeners kept in a `Set` of callbacks.
#[test]
fn a_container_class_is_used_untyped() -> TestResult {
    verify_node_parity("container_classes_as_any")
}

/// A collection made with a declared `any` element type, or for a slot of one,
/// holds any value, whatever its first items are.
#[test]
fn declared_any_collections() -> TestResult {
    verified_program("declared_any_collections", &[]).map(drop)
}
