//! A type parameter that stands only inside a union parameter.

use crate::common::TestResult;
use crate::verify_decided_difference;

/// WAITING FOR #710, not a decided difference: the function takes a copy of the
/// caller's `Map` or `Set`, and its write is lost. #710 names the type argument at the
/// call, which makes this test fail: then drop the `.stdout` in favour of
/// `.node.stdout` and call `verified_program`.
#[test]
fn union_only_type_parameters() -> TestResult {
    verify_decided_difference("union_only_type_parameters")
}
