//! A value held at a `Protocol`, asked for the object it is.
//!
//! A value of a protocol answers the members the protocol declares. Python also
//! asks it what no member says: its class, its text, what it equals. On main
//! `isinstance` of such a value was refused, its text was `[object Object]`, and
//! two of them compared by the record built from each.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `isinstance` of a parameter, a field and an item
/// of a list held at a protocol, of one class and of a tuple of them, and the
/// attributes of the class it was found to be.
///
/// Type preservation: the parameter stays the protocol's type.
#[test]
fn isinstance_of_a_protocol_value() -> TestResult {
    let program = verified_program("protocol_isinstance")?;
    ensure(
        program.contains("who: Named"),
        "a parameter of a protocol lost its type",
    )?;
    verified_program("protocol_record_isinstance")?;
    verified_program("protocol_generic_isinstance").map(drop)
}

/// Behaviour, against `CPython`: `isinstance` of a class, a union, an `object` and
/// a value of another protocol against a `@runtime_checkable` protocol, one that
/// extends another included.
#[test]
fn isinstance_against_a_protocol() -> TestResult {
    verified_program("protocol_runtime_checkable")?;
    verified_program("protocol_attribute_only_stored").map(drop)
}

/// Behaviour, against `CPython`: class patterns that name a class or a protocol,
/// with `as`, keywords and guards, `isinstance` of an `Any` against a protocol,
/// and the slot `Protocol | None`.
#[test]
fn a_match_finds_the_class_behind_a_protocol() -> TestResult {
    verified_program("protocol_match_and_narrowing").map(drop)
}

/// Behaviour, against `CPython`: an `Any` goes into a slot of a protocol as the
/// object it is, and one without the members raises.
#[test]
fn an_any_fills_a_protocol_slot() -> TestResult {
    verified_program("protocol_from_any").map(drop)
}

/// Behaviour, against `CPython`: `print`, `str`, `repr`, `type`, `==` and `is` of a
/// value of a protocol, and `in`, `index`, `count` and `remove` of a list of them,
/// ask the object.
#[test]
fn a_protocol_value_is_its_object() -> TestResult {
    verified_program("protocol_object_kept")?;
    verified_program("protocol_items_compared")?;
    verified_program("protocol_identity").map(drop)
}

/// Behaviour, against `CPython`: the `repr` and `==` a dataclass generates ask the
/// objects in its fields of a protocol, in a frozen dataclass and in a container.
#[test]
fn a_dataclass_shows_and_compares_protocol_fields() -> TestResult {
    verified_program("protocol_in_dataclasses").map(drop)
}

/// Behaviour, against `CPython`: `isinstance` narrows a variable of the module, the
/// variable of a comprehension and an attribute, not only a local.
#[test]
fn isinstance_narrows_outside_functions() -> TestResult {
    verified_program("narrowing_outside_functions").map(drop)
}

/// Behaviour, against `CPython`: two equal instances of a frozen dataclass held as
/// `Any` or `object` are not the same object, nor are `1`, `1.0` and `True`.
#[test]
fn equal_objects_without_a_static_type_are_two() -> TestResult {
    verified_program("any_identity")?;
    verified_program("identity_of_equal_numbers").map(drop)
}
