//! What `console.log` draws for a value without a drawing of its own Rust type.

use crate::common::TestResult;
use crate::verified_program;

/// A value of a library type that has no Rust type is stored without its type, and is
/// drawn as the value it is, not as Rust's `Debug` text of the carrier.
///
/// Behaviour, against Node: such a value alone, in a list, a tuple, a record, a `Map`, a
/// `Set`, an optional and a nested list; printed, in a template, as `String(..)`, joined.
#[test]
fn values_of_library_types_are_drawn_as_what_they_hold() -> TestResult {
    verified_program("values_of_library_types_drawn", &[]).map(drop)
}

/// A host object is drawn as Node draws it, alone and in every container.
///
/// Behaviour, against Node: a regular expression, typed arrays, a `URL`, promises in each
/// state, generators and weak containers, at each depth; a tuple of thirteen.
#[test]
fn host_values_are_drawn_in_containers() -> TestResult {
    verified_program("host_values_drawn_in_containers", &[]).map(drop)
}

/// A promise and a generator are still there when the object that holds them is seen
/// without its type.
///
/// Behaviour, against Node: both awaited and stepped after the crossing, printed, and
/// written as JSON.
#[test]
fn promises_survive_an_untyped_view_of_their_object() -> TestResult {
    verified_program("objects_holding_promises_seen_untyped", &[]).map(drop)
}

/// A promise is awaited, and a generator stepped, after their object was seen in an
/// `unknown[]`: the field is the object it was, not `null`.
///
/// Behaviour, against Node: the object itself, in a list, in a `Map`, in a field, and
/// given to a generic function.
#[test]
fn promises_are_used_after_an_untyped_list() -> TestResult {
    verified_program("promises_used_after_an_untyped_list", &[]).map(drop)
}
