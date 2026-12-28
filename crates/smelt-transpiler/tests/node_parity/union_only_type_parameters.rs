//! A type parameter that stands only inside a union parameter.

use crate::common::TestResult;
use crate::verify_decided_difference;

/// A defect, not a decided difference: Node prints `map 1 false` and `cleared 0`. The
/// function writes to a converted copy of the caller's `Map` or `Set`. The fix makes
/// this test fail: then drop the `.stdout` in favour of `.node.stdout` and call
/// `verified_program`.
#[test]
fn union_only_type_parameters() -> TestResult {
    verify_decided_difference("union_only_type_parameters")
}
