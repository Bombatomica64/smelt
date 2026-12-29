//! Values read for the last time.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The last read of a value hands it over: the emitted Rust neither copies it
/// nor changes what the program sees through another handle, in a statement
/// that reads it twice, or after it is freed. A template that repeats a value
/// it was handed is a use-after-move compile error.
///
/// Layout, on the same source: `optional`, `nullish` and `union` erase their
/// value without a copy.
#[test]
fn given_up_values() -> TestResult {
    let program = verified_program("given_up_values", &[])?;
    for name in ["optional", "nullish", "union"] {
        let body = program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}"))
            .map_or("", |(body, _)| body);
        ensure(
            !body.is_empty() && !body.contains(".clone()"),
            format!("`{name}` copies the value it gives up:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a value whose conversion is written once for each
/// of its parts is made once and handed on once: tuples and unions of them
/// through `any`, from a variable, a call, a container, a promise and a function.
#[test]
fn values_converted_by_parts() -> TestResult {
    verified_program("values_converted_by_parts", &[]).map(drop)
}
