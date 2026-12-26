//! `===` of functions, whatever holds them.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// `off(listener)` finds the function `on` was given, where the comparison is
/// in a closure at any depth, or in a function that closure calls. It did not
/// compile (E0609, E0308): a parameter was owned for a comparison in the body
/// itself only. An erased method lends a callback it only calls (E0614 before).
///
/// Planted, each alone: only the closures of the body itself, only the calls of
/// the body itself, `&*` of an erased callable (each does not compile).
#[test]
fn removed_listeners() -> TestResult {
    let program = verified_program("removed_listeners", &[])?;
    ensure(
        program.contains("fn relay(&self, listener: &dyn Fn("),
        format!("a callback that is only called stays borrowed:\n{program}"),
    )?;
    verify_node_parity("removed_listeners")
}
