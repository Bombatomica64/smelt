//! A record built from another object, property by property.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A `null` of an untyped object is read as `null` or absent, never converted to
/// the number, text or date the property holds otherwise.
///
/// Planted: a `null` converted as a value.
#[test]
fn null_properties_read_typed() -> TestResult {
    verify_node_parity("null_properties_read_typed")
}

/// A key the other record keeps only as an optional value is absent where that is
/// empty, for `in` and for `Object.keys`.
///
/// Planted: a key that is always there.
#[test]
fn keys_of_a_generic_record_copy() -> TestResult {
    verify_node_parity("keys_of_a_generic_record_copy")
}

/// A `Record<T>` at `Record<T | null>` is another Rust type, so its properties are
/// converted, a function and a list among them.
///
/// Planted: the handle taken as it is.
#[test]
fn record_at_wider_type_parameter() -> TestResult {
    verify_node_parity("record_at_wider_type_parameter")
}

/// `structuredClone` of a record with a getter and a `null` beside values nothing
/// clones. Only the types a clone may reach have a copy of their own.
///
/// Planted: every record of the program.
#[test]
fn clones_next_to_others() -> TestResult {
    let source = crate::verified_program("clones_next_to_others", &[])?;
    crate::common::ensure(
        source.contains("SmeltStructuredClone for Box")
            && !source.contains("SmeltStructuredClone for Counter"),
        "a clone of a record nothing clones",
    )
}
