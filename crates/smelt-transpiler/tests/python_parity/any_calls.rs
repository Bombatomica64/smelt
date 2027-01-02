//! What a value typed `Any` answers: the names and the number of a method's
//! arguments, the views of a dictionary, a loop over a deque, and the methods
//! of the program's classes wherever they are written.

use super::class_methods_across_modules::verified_modules;
use crate::common::TestResult;
use crate::verify_python_parity;

/// Behaviour, against `CPython`: methods of a class of the program, of an
/// instance below it and of each builtin type, called with arguments by name,
/// too few, too many, given twice and unknown.
#[test]
fn any_calls_by_name() -> TestResult {
    verify_python_parity("any_calls_by_name")
}

/// Behaviour, against `CPython`: a view of the keys, the values or the items
/// shows the dictionary as it is when asked, compares as `CPython` compares it
/// and is no set.
#[test]
fn any_dictionary_views() -> TestResult {
    verify_python_parity("any_dictionary_views")
}

/// Behaviour, against `CPython`: a loop over a deque raises once the deque was
/// changed, at the same length too.
#[test]
fn any_deque_loops() -> TestResult {
    verify_python_parity("any_deque_loops")
}

/// Behaviour, against `CPython`: a method, `in`, a loop, `+` and `[]` that run
/// code of a class of the same module end what a test proved.
#[test]
fn any_calls_run_program_code() -> TestResult {
    verify_python_parity("any_calls_run_program_code")
}

/// Behaviour, against `CPython`: a method called in a comprehension and in a
/// nested function, one named as a field of another class, and
/// `Counter.update`.
#[test]
fn any_counters_and_fields() -> TestResult {
    verify_python_parity("any_counters_and_fields")
}

/// Behaviour, against `CPython`: a method that only a module lowered later
/// writes is called, and may change what a test proved.
#[test]
fn any_method_of_a_later_module() -> TestResult {
    verified_modules("any_method_of_a_later_module")
}

/// Behaviour, against `CPython`: a lambda or a function of `operator` with no written type
/// takes values of any type, in a dictionary, a list, a tuple, a conditional and a module variable.
#[test]
fn functions_of_any_values() -> TestResult {
    verify_python_parity("functions_of_any_values")
}
