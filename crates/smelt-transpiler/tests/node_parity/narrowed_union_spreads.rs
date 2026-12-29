//! Spreads of a list or a set that a test found in an optional union.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `[...v]`, `[...v, x]` and `f(...v)` take the list
/// out of a `number[] | string | undefined` a test proved to hold one.
#[test]
fn narrowed_union_spreads() -> TestResult {
    verified_program("narrowed_union_spreads", &[]).map(drop)
}
