//! A callback parameter with a fallback, or chosen between two functions.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `pick ?? (() => true)` holds functions of two
/// signatures, and the one it chooses is called as itself.
#[test]
fn callback_fallbacks() -> TestResult {
    verified_program("callback_fallbacks", &[]).map(drop)
}
