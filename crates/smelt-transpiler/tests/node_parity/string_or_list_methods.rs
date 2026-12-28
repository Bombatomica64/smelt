//! A method of both strings and arrays, called on a union of the two.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: the value decides which method runs, through `?.`
/// and in a class field too, and its arguments and receiver run once. Methods
/// that a `Set`, a `Map` and an array share run on the value held as well.
#[test]
fn string_or_list_methods() -> TestResult {
    verified_program("string_or_list_methods", &[]).map(drop)
}
