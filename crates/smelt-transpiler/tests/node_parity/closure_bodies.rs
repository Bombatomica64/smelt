//! The control flow of a closure's body.

use crate::common::TestResult;
use crate::verified_program;

/// Rule (#472): a closure's body is written as a function's is.
///
/// Behaviour, against Node: loops with `break`, `continue` and labels, a
/// `switch`, a `return` out of a loop and `try`/`catch`, in a function, in a
/// closure and in an `async` closure.
#[test]
fn a_closure_runs_the_control_flow_a_function_does() -> TestResult {
    verified_program("closure_bodies", &[])?;
    Ok(())
}
