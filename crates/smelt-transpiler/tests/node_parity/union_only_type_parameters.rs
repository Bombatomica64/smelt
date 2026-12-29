//! A type parameter that stands only inside a union parameter.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: a function whose type parameter only a union names
/// writes the caller's own `Map` or `Set`.
#[test]
fn union_only_type_parameters() -> TestResult {
    verified_program("union_only_type_parameters", &[]).map(drop)
}
