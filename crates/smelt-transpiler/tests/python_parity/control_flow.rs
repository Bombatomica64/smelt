//! Loops, branches and the ways out of them.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: a loop in each arm of a branch, conditions
/// with `and`, `or` and `not` whose operands call, `while`/`for` with `else`,
/// `break`, `continue`, `return` and `raise` out of several levels, `match` and
/// `try` in loops and loops in them, in a function and a method.
#[test]
fn loops_in_every_position() -> TestResult {
    verified_program("loops_in_every_position").map(drop)
}
