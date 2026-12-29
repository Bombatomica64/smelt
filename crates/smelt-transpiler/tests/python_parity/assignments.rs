//! Names given a value by something other than one plain assignment: `:=`, `a = b = v`,
//! a store in one branch, and a function whose results `ty` infers.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `:=` in every place an expression goes, seen after
/// the comprehension, loop or test that holds it, and what a test of it proves.
///
/// Type preservation: `(step := current) is not None` leaves `step` a `Node`.
#[test]
fn assignment_expressions() -> TestResult {
    let program = verified_program("assignment_expressions")?;
    ensure(
        program.contains("let mut step: Option<Node>;")
            && program.contains("let value: Option<SmeltPyInt>;")
            && !program.contains("SmeltPyValue"),
        "a name that `:=` binds lost its type",
    )
}

/// Behaviour, against `CPython`: the value of `a = b = v` is made once, every target
/// is that object, and the targets are stored from left to right.
#[test]
fn chained_assignments() -> TestResult {
    verified_program("chained_assignments").map(drop)
}

/// Behaviour, against `CPython`: functions without a return annotation, among them
/// ones that return tuples of different types, which the caller unpacks.
#[test]
fn inferred_results() -> TestResult {
    verified_program("inferred_results").map(drop)
}

/// Behaviour, against `CPython`: a name first stored in a branch or a loop and read
/// after it, and `next` and `max` with a default.
#[test]
fn names_bound_in_branches() -> TestResult {
    verified_program("names_bound_in_branches").map(drop)
}
