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

/// Behaviour, against Node: ordinary programs in which no operation on a list,
/// map, set, record or tuple stores a `number` into an int32 slot. Each builds
/// and keeps its fractions: what a callback returns goes into the result, a
/// copy has a number of its own, and a name of a wider type may be read.
///
/// Type preservation: the element stays an `i32` field.
#[test]
fn int32_containers() -> TestResult {
    let program = verified_program("int32_containers", &[])?;
    ensure(
        program.contains("column: i32") && program.contains("column: f64"),
        format!("both records keep their own type:\n{program}"),
    )
}

/// Behaviour, against Node: an `int32` argument reaches the method however it
/// is called: on a subclass, through an interface, an abstract method, `super`
/// or `?.`.
///
/// Type preservation: the parameter is an `i32`.
#[test]
fn int32_calls() -> TestResult {
    let program = verified_program("int32_calls", &[])?;
    ensure(
        program.contains("to: i32") && program.contains("by: i32"),
        format!("the parameters are i32:\n{program}"),
    )
}

/// Behaviour, against Node: what the prover accepts as an argument, counters,
/// `Math.max` and records among them, keeps its value in methods and functions.
///
/// Type preservation: the parameter is an `i32`.
#[test]
fn int32_proven() -> TestResult {
    let program = verified_program("int32_proven", &[])?;
    ensure(
        program.contains("n: i32"),
        format!("the parameter is an i32:\n{program}"),
    )
}
