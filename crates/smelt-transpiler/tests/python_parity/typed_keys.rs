//! Set members, dict keys and searched items that are compared and hashed by a
//! rule of their own type.
//!
//! Each was a key through its erasure, so that one `set[float]` brought the whole
//! erased runtime into the program.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A program that keeps such keys has nothing erased in it.
fn without_the_erased_runtime(fixture: &str) -> TestResult {
    ensure(
        !verified_program(fixture)?.contains("SmeltUnknown"),
        format!("a key of `{fixture}` is erased"),
    )
}

/// Behaviour, against `CPython`: `0.0` and `-0.0` are one key, and `1`, `1.0` and
/// `True`; `2**53 + 1` is not the `float` beside it. The same inside tuples, frozen
/// sets, optional values and unions.
#[test]
fn numbers_texts_and_tuples() -> TestResult {
    without_the_erased_runtime("typed_keys_of_scalars")
}

/// Behaviour, against `CPython`: an instance is the object it is, what its
/// `__hash__` says, or the fields of its frozen dataclass; one of a dataclass that
/// is not frozen has no hash.
#[test]
fn instances() -> TestResult {
    without_the_erased_runtime("typed_keys_of_instances")
}

/// Behaviour, against `CPython`: `in`, `index`, `count` and `remove` of a list of a
/// union find the same object or an equal one, a `nan` only as itself; a list as a
/// dict key is refused.
#[test]
fn searches_of_a_list_of_a_union() -> TestResult {
    without_the_erased_runtime("typed_searches_of_unions")
}

/// Behaviour, against `CPython`: every operation of a list and a tuple on numbers and
/// texts, instances, lists and functions in a union, and of a set and a dict on keys
/// of three kinds. One that asks for the erased runtime where the plan of the program
/// has none stops the build.
#[test]
fn every_operation_of_a_container() -> TestResult {
    without_the_erased_runtime("typed_container_operations")
}

/// Behaviour, against `CPython`: the same inside a `try`, where what an operation
/// raises has a handler to reach.
#[test]
fn operations_of_a_container_in_a_try() -> TestResult {
    without_the_erased_runtime("typed_operations_in_a_try")
}

/// Behaviour, against `CPython`: functions, exceptions and the members of an `Enum`
/// are the objects they are, an `IntEnum` member is its number beside an `int`.
#[test]
fn functions_enums_and_errors() -> TestResult {
    verified_program("keys_of_functions_enums_and_errors").map(drop)
}
