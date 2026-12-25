//! `console.log` of functions, alone and inside other values.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A function prints its name wherever it is held.
#[test]
fn a_function_prints_its_name() -> TestResult {
    verify_node_parity("printed_functions")
}

/// The names are kept in a program that uses a function's name nowhere else.
#[test]
fn the_only_function_prints_its_name() -> TestResult {
    verify_node_parity("one_printed_function")
}

/// Inside a record and a list, with nothing else that needs the names.
#[test]
fn a_held_function_prints_its_name() -> TestResult {
    verify_node_parity("functions_printed_inside_values")
}

/// `console.log` tells an async function, a generator and an async generator from
/// a plain function: declared, an arrow, in an object and as `unknown`.
#[test]
fn a_function_prints_its_kind() -> TestResult {
    verify_node_parity("function_kinds")
}
