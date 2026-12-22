//! How a call's arguments bind to its callee's parameters.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A list spread into fixed parameters binds them by position, erased or not,
/// on the named-function, method, and closure paths alike. An argument after
/// the spread lands where the list's run-time length puts it.
#[test]
fn list_spread_into_fixed_params() -> TestResult {
    let program = verified_program("list_spread_into_fixed_params", &[])?;
    ensure(
        !program.contains(
            "into_live_smelt_unknown(), SmeltUnknown::Undefined, SmeltUnknown::Undefined)",
        ),
        format!("a spread list was passed whole as the first argument:\n{program}"),
    )
}

/// Arguments a callee without a rest parameter ignores are still evaluated,
/// in order, on the closure, lifted-item, and value call paths.
#[test]
fn surplus_arguments_evaluated() -> TestResult {
    verified_program("surplus_arguments_evaluated", &[]).map(drop)
}
