//! Containers and instances found in a union with an arm of a type parameter.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: what `instanceof` or `Array.isArray` finds in a
/// `Map<string, T> | T` is the caller's own, so a write through it, directly or
/// in a function it is handed to, is seen by the caller.
#[test]
fn union_arm_writes() -> TestResult {
    verified_program("union_arm_writes", &[]).map(drop)
}
