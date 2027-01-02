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

/// Behaviour, against `CPython`: a name that is first `None` takes a value of no static
/// type later, in a loop or a branch, and so does one in `size, end = 0, None`, which was
/// Rust that did not compile. Later values of known types still give it their type.
#[test]
fn names_first_given_none() -> TestResult {
    let program = verified_program("names_first_given_none")?;
    ensure(
        program.contains("Option<String>"),
        "`size, end = 0, None` with a later `str` is no `Option<String>`",
    )
}

/// Behaviour, against `CPython`: a name that is first `None` and is then given by a loop,
/// an unpacking or `:=`, with typed values and with values of type `Any`.
///
/// Type preservation: the names of typed values are an `Option` of their type.
#[test]
fn names_first_given_none_by_loops() -> TestResult {
    let program = verified_program("names_first_given_none_by_loops")?;
    ensure(
        program.contains("let mut line: Option<String>"),
        "the name of a loop over `str`s is no `Option<String>`",
    )
}
