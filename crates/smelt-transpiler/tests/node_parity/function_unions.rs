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

/// A call through a union of function types that take the same parameters
/// (`Sync | Later`, `((n: number) => Small) | ((n: number) => Named)`) runs
/// whichever arm the value holds and answers the union of the arms' results
/// (`shared_parameters_call_signature`, and `project_union_value` converting
/// each arm to that signature). Main typed the call by the FIRST arm: a
/// `Later` value panicked ("union guard selected an excluded member"), and
/// reading a field only the second arm's class has did not compile.
///
/// Behaviour, against Node: each handler's answer, a promise awaited, and
/// the class each maker built. Type preservation: each call result is a
/// generated union, never the first arm's type or `SmeltUnknown`. Planted
/// defect (2026-12-22, restored after): answering the first arm again
/// (`shared_parameters_call_signature` returning `None`) fails the build.
#[test]
fn union_callee_dispatch() -> TestResult {
    let program = verified_program("union_callee_dispatch", &[])?;
    for local in ["out", "made"] {
        let declared = format!("let {local}: SmeltUnion");
        ensure(
            program.contains(&declared),
            format!("`{local}` is the union of the arms' results:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `typeof` of a value declared `Function`, alone and in a
/// union. It answered `object`.
#[test]
fn typeof_a_value_of_the_type_function_is_function() -> TestResult {
    verified_program("typeof_a_function_type", &[]).map(drop)
}
