//! What a module body evaluates: a value nothing reads is not built, an effect
//! always runs.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_python_parity};

/// Behaviour, against `CPython`: the calls and the exceptions in assignments
/// nothing reads run once each, in source order.
#[test]
fn unread_module_values() -> TestResult {
    verify_python_parity("unread_module_values")
}

/// Behaviour, against `CPython`: a module variable bound to another instance
/// (in a loop, by a function's `global`, to a subclass, to `None`) is the new
/// one from there on, and the first one stays what other names have.
#[test]
fn a_module_variable_takes_another_instance() -> TestResult {
    let program = verified_program("instances_bound_again")?;
    ensure(
        !program.contains("Stack<SmeltUnknown>"),
        "the declared `Stack[int]` lost its type",
    )
}

/// Behaviour, against `CPython`: a module variable whose first assignment
/// stands in a loop or a branch is stored each time that block runs.
#[test]
fn a_module_variable_assigned_in_a_block_first() -> TestResult {
    verify_python_parity("assigned_in_a_block_first")
}

/// Behaviour, against `CPython`: names that a module or a class binds several at once are
/// read from functions and written by `global`.
#[test]
fn module_names_from_an_unpacking() -> TestResult {
    verify_python_parity("module_names_from_an_unpacking")
}
