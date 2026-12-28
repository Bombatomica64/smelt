//! Class instances, and objects of one value type, seen from the untyped side:
//! `any` and `unknown` hold the object itself, never a copy of it.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_decided_difference};

/// What a method writes is read through `any`, and what is written through
/// `any` is read by a method: fields, inherited and private ones, a getter, an
/// arrow property, properties the class does not declare.
///
/// Type preservation, on the same source: the fields keep their types.
#[test]
fn instance_methods_through_any() -> TestResult {
    let program = verified_program("instance_methods_through_any", &[])?;
    ensure(
        program.contains("rows: SmeltList<f64>"),
        "the instance's list is not typed",
    )
}

/// Key listing, `in`, spread, `Object.assign`, `delete`, `for..in`, a computed
/// key, a `Map` key and a replaced method.
#[test]
fn instance_properties_through_any() -> TestResult {
    verified_program("instance_properties_through_any", &[]).map(drop)
}

/// A setter runs when the untyped side writes, inherited and overridden ones
/// too; a property with a getter alone refuses the write with a `TypeError`.
#[test]
fn instance_accessors_through_any() -> TestResult {
    verified_program("instance_accessors_through_any", &[]).map(drop)
}

/// Instances of generic, derived and abstract classes, and one that holds
/// itself.
#[test]
fn derived_instances_through_any() -> TestResult {
    verified_program("derived_instances_through_any", &[]).map(drop)
}

/// A list or dictionary of functions a method stored is called from the untyped
/// side, and a function the untyped side adds is called by a method.
#[test]
fn instance_callbacks_through_any() -> TestResult {
    verified_program("instance_callbacks_through_any", &[]).map(drop)
}

/// An array, dictionary, `Map` or `Set` made by untyped code and stored in a
/// typed field stays one object with its field.
#[test]
fn instance_containers_through_any() -> TestResult {
    verified_program("instance_containers_through_any", &[]).map(drop)
}

/// An object whose properties share one type, passed through `any` or through
/// the bound of a type parameter: the callee writes the caller's object.
#[test]
fn dictionary_through_any() -> TestResult {
    verified_program("dictionary_through_any", &[]).map(drop)
}

/// `delete` through `any` takes a field from the instance itself: a typed read,
/// `in`, `Object.keys`, a spread, JSON and `console.log` all miss it, through
/// every other holder too, and one written again comes last.
#[test]
fn untyped_delete_reaches_instance() -> TestResult {
    verified_program("untyped_delete_reaches_instance", &[]).map(drop)
}

/// `Reflect.deleteProperty` of an untyped, typed, listed and proxied object,
/// called and read as a value; the receiver of a `delete` is read once.
#[test]
fn reflect_delete_property() -> TestResult {
    verified_program("reflect_delete_property", &[]).map(drop)
}

/// A `delete` answers `true` for a key that is not there, and one through `any`
/// empties an array's slot and takes a named property of an array or a function.
#[test]
fn delete_answers() -> TestResult {
    verified_program("delete_answers", &[]).map(drop)
}

/// A sealed or frozen object keeps the property `Reflect.deleteProperty` names.
#[test]
fn reflect_delete_sealed() -> TestResult {
    verified_program("reflect_delete_sealed", &[]).map(drop)
}

/// Rule: a spread, `Object.assign` and an object rest copy the own properties of an
/// instance into a plain object.
///
/// Behaviour, against Node: the copy of an instance, typed or behind `any`, of a
/// subclass and of an object with a prototype has no class name when it is printed, alone
/// and beside a text, has `Object.prototype`, is not the instance, and has none of its
/// methods and getters.
#[test]
fn copied_instances() -> TestResult {
    verified_program("copied_instances", &[]).map(drop)
}

/// An instance taken out of an untyped object at its class type is the instance
/// the object holds: a method's write to a list and to a number both land there.
#[test]
fn typed_handle_on_untyped_instance() -> TestResult {
    verified_program("typed_handle_on_untyped_instance", &[]).map(drop)
}

/// An instance held as `any` or as an `Iterable<unknown>` is iterated by the
/// `[Symbol.iterator]()` of its class, its own or an inherited one.
#[test]
fn an_instance_held_as_any_is_iterated_by_its_class() -> TestResult {
    verified_program("instances_iterated_as_any", &[]).map(drop)
}

/// `{ ...o }` and `{ ...rest }` of an instance, a generic one, a frozen object and a
/// plain one: what a property holds is one object, seen by the copy and the source.
#[test]
fn copies_share_parts() -> TestResult {
    verified_program("copies_share_parts", &[]).map(drop)
}

/// A write through `any` to a dictionary in a list, a `Map` or another dictionary
/// reaches the typed holder of that dictionary.
#[test]
fn dictionaries_in_containers_as_any() -> TestResult {
    verified_program("dictionaries_in_containers_as_any", &[]).map(drop)
}

/// An instance of a class with no fields read back from `any` (a field, a list
/// element, a `Map` value, an argument) is the one that went in, and two of
/// them stay two: a bare class, one with only methods, only a private field,
/// only statics, and a generic one.
#[test]
fn empty_instances_through_any() -> TestResult {
    let program = verified_program("empty_instances_through_any", &[])?;
    ensure(
        !program.contains("let back: Token = Default::default();"),
        "an instance read back is a new one",
    )
}

/// An instance of a subclass read back as its base, which has no fields, is
/// still of the subclass, and its own method runs.
#[test]
fn subclass_instances_as_empty_base() -> TestResult {
    verified_program("subclass_instances_as_empty_base", &[]).map(drop)
}

/// A decided difference, not Node parity: Node does not check a declared type
/// and prints `accepted`. Smelt's typed slot holds an instance, so a number, a
/// boolean or a string there throws a catchable `TypeError`, for a class with
/// no fields as for one with fields.
#[test]
fn a_value_that_is_no_empty_instance_throws() -> TestResult {
    verify_decided_difference("values_that_are_no_empty_instance")
}
