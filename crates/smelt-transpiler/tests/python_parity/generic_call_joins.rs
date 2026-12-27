//! Generic calls whose type parameters come from lambdas or from arguments of
//! different types.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A lambda takes its parameter types from what the rest of the call binds,
/// and what it returns binds the rest; arguments with no common type bind a
/// parameter to their union.
///
/// Behaviour, against `CPython`: a lambda before or after the value it
/// receives, by keyword, for an optional callable, capturing a local and
/// freezing a loop variable, chained through a second lambda, nested in a
/// function generic over the same `TypeVar`, and one whose result widens what
/// it receives (`twice(2, lambda n: n / 2)`). Joins of builtins, classes,
/// lists and `None`, in both orders, each value printing as itself; arguments
/// are evaluated once, in order.
///
/// Type preservation: the callees stay generic, and a joined argument enters
/// as the union's own enum. Planted defects (2026-12-22, restored after): not
/// lowering a lambda again at the settled types, and passing `None` as a bare
/// constant, each fail this test.
#[test]
fn generic_call_joins() -> TestResult {
    let program = verified_program("generic_call_joins")?;
    for signature in [
        "fn check<T: ",
        "fn twice<T: ",
        "fn chain<T: ",
        "fn either<T: ",
        "fn outer<U: ",
        "fn pair<T: ",
        "fn three<T: ",
        "fn shown<T: ",
    ] {
        ensure(
            program.contains(signature),
            format!("missing `{signature}` in:\n{program}"),
        )?;
    }
    for call in [" = three(", " = pair("] {
        ensure(
            program
                .lines()
                .filter(|line| line.contains(call))
                .all(|line| !line.contains("smelt_unknown")),
            format!("a `{call}..)` erases an argument or its result:\n{program}"),
        )?;
    }
    Ok(())
}
