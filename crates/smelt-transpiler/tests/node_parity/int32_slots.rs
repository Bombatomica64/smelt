//! `int32` from `"bun"`: slots that hold only proven values.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: every kind of store into an int32 slot (a default
/// parameter, a property of a literal inside a list, a map or a conditional, an
/// assignment inside an expression, `super(..)`, a setter, a module variable)
/// keeps the number the program stored, and every read is a `number`.
///
/// Type preservation, on the same source: the slots are `i32` fields and
/// parameters, an optional one `Option<i32>`.
#[test]
fn int32_stores() -> TestResult {
    let program = verified_program("int32_stores", &[])?;
    for expected in ["column: i32", "line: Option<i32>", "sides: i32"] {
        ensure(
            program.contains(expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    Ok(())
}
