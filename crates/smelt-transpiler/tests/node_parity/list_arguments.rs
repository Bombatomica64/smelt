//! Lists built for a call: array literals and rest arguments of a generic
//! callee.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity};

/// `fill([a, b])` in `make<T>` is a list of `make`'s own `T`.
///
/// Type preservation, on the same source: the callers keep their parameter.
#[test]
fn a_list_of_the_callers_type_parameter_is_typed() -> TestResult {
    let program = verified_program("forwarded_list_arguments", &[])?;
    for name in ["make", "pick", "forward"] {
        let function = generated_fn(&program, name)?;
        ensure(
            !function.contains("SmeltUnknown"),
            format!("`{name}` erases the list it passes:\n{function}"),
        )?;
    }
    Ok(())
}

/// Rest arguments of functions, methods and functions held by an object.
#[test]
fn rest_arguments_are_one_list() -> TestResult {
    verify_node_parity("rest_argument_lists")
}

/// The list of the rest arguments has the type the call resolves: `fill(s, 1)`
/// on a `Stack<number | null>` passes the very stack.
#[test]
fn rest_arguments_have_the_type_of_the_call() -> TestResult {
    verify_node_parity("rest_argument_lists_at_the_call")
}
