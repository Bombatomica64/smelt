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

/// Behaviour, against `CPython`: a name of the module that is read before a statement
/// binds it raises a `NameError` that a `try` catches, by the read itself and by the
/// function that does it.
#[test]
fn names_bound_late() -> TestResult {
    verify_python_parity("names_bound_late")
}

/// Behaviour, against `CPython`: a name that gets values of several types holds the one
/// it got last, where a loop over nothing gives it none, and where a function reads it.
#[test]
fn names_of_several_types() -> TestResult {
    verify_python_parity("names_of_several_types")
}

/// Behaviour, against `CPython`: a parameter, an annotated name, one of an unpacking and
/// one of an earlier loop keep their value where a loop over nothing gives them none.
#[test]
fn names_kept_by_loops() -> TestResult {
    verify_python_parity("names_kept_by_loops")
}

/// Behaviour, against `CPython`: a class takes the parts of one value, which is made once.
#[test]
fn class_unpacking() -> TestResult {
    verify_python_parity("class_unpacking")
}

/// Behaviour, against `CPython`: a class of any kind takes the parts of one value, and
/// shows no name of the compiler's own.
#[test]
fn class_unpacking_kinds() -> TestResult {
    verify_python_parity("class_unpacking_kinds")
}

/// Behaviour, against `CPython`: a name that several loops bind to values of different
/// types is what the last loop with an item left in it.
#[test]
fn names_of_several_loops() -> TestResult {
    verify_python_parity("names_of_several_loops")
}

/// Behaviour, against `CPython`: a function that is named before the names it reads are
/// bound raises where it runs too early, and nowhere else.
#[test]
fn names_read_late() -> TestResult {
    verify_python_parity("names_read_late")
}
