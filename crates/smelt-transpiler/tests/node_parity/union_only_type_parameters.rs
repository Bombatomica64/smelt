//! A type parameter that stands only inside a union parameter.

use crate::common::TestResult;
use crate::verified_program;

/// The function writes to the caller's own `Map` or `Set`, not to a converted copy.
#[test]
fn union_only_type_parameters() -> TestResult {
    verified_program("union_only_type_parameters", &[]).map(drop)
}
