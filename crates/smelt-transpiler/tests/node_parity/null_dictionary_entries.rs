//! `null` in an untyped object that is read as a dictionary.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `null` is an entry of a `Record<string, T | null>`,
/// and throws a `TypeError` where the values are text.
#[test]
fn null_dictionary_entries() -> TestResult {
    verified_program("null_dictionary_entries", &[]).map(drop)
}
