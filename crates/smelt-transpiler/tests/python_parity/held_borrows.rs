//! Fields of shared objects used where they are.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: an operation on an attribute finds the value
/// it held when it was read, also where the argument gives the object another
/// list, and where an object goes into its own list.
#[test]
fn field_used_in_place() -> TestResult {
    verified_program("field_used_in_place").map(drop)
}

/// Behaviour, against `CPython`: a list read out of an object, a list or a dictionary is
/// walked to its end while a method that is called writes what it was read from.
#[test]
fn lists_walked_while_their_object_changes() -> TestResult {
    verified_program("lists_walked_while_their_object_changes").map(drop)
}
