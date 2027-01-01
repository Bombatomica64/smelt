//! The text of a `String` or `Number` object with properties of its own.

use crate::common::TestResult;
use crate::{verified_program, verify_node_parity};

/// Behaviour, against Node: `String(e)`, a template, `+`, `toString`, `join` and
/// the text of a list give the text the object holds, for an `e` typed as an
/// intersection of `string` with an object type. They gave `[object Object]`.
#[test]
fn boxed_primitive_text() -> TestResult {
    verify_node_parity("boxed_primitive_text")
}

/// Behaviour, against Node: arithmetic, a comparison, an index, a `string` slot
/// and `JSON.stringify` read the primitive a wrapper holds. Arithmetic gave
/// `NaN`, and a `string` slot `[object Object]`.
#[test]
fn boxed_primitive_reads() -> TestResult {
    verify_node_parity("boxed_primitive_reads")
}

/// `Object("ab")` is a `String` object as `new String("ab")` is: its `typeof`,
/// `in`, keys, items and methods. It was the plain string.
#[test]
fn boxed_strings() -> TestResult {
    verified_program("boxed_strings", &[]).map(drop)
}

/// The characters of a `String` object are its own read-only properties, listed by
/// `Object.keys` and described so, and a copy made property by property keeps them.
#[test]
fn string_objects_own_their_characters() -> TestResult {
    verified_program("string_objects_own_their_characters", &[]).map(drop)
}

/// `s[i]` of a parameter typed `String` reads the character, of a string and of a
/// `String` object. It gave `undefined`. A write of a character or of `length`
/// throws a `TypeError`, by whatever name the object is reached; it was made.
#[test]
fn string_object_characters_are_read_only() -> TestResult {
    verified_program("string_object_characters_are_read_only", &[]).map(drop)
}

/// `delete` of a character or of the `length` of a `String` object answers `false` and
/// leaves it; it answered `true`.
#[test]
fn characters_of_a_string_object_are_not_deleted() -> TestResult {
    verified_program("characters_of_a_string_object_are_not_deleted", &[]).map(drop)
}
