//! Values and calls of a union of function types.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// An `async` function value (`const slow: Later = async (..) => ..`, an
/// `async function`) passed where a union of function types is expected
/// lands in the arm that returns its promise: the async flag its type keeps
/// does not change the emitted callable (`inject_union_value`). Main found no
/// arm equal to the async type and passed the bare closure (E0308).
///
/// Behaviour, against Node: the handlers are stored and counted, keep their
/// identity, and the promises resolve. Type preservation: each async value is
/// wrapped in the union's promise arm, the sync one in its own arm. Planted
/// defect (2026-12-22, restored after): requiring an exact arm again fails the
/// build (E0308).
#[test]
fn async_function_union_arm() -> TestResult {
    let program = verified_program("async_function_union_arm", &[])?;
    let wrapped = program
        .lines()
        .filter(|line| line.contains(".add(SmeltUnion") && line.contains("::M1("))
        .count();
    ensure(
        wrapped == 2,
        format!("both async handlers take the promise arm:\n{program}"),
    )?;
    Ok(())
}
