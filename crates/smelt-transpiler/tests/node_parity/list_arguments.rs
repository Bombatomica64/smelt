//! Lists built for a call: array literals and rest arguments of a generic
//! callee.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity};

/// `fill([a, b])` in `make<T>` is a list of `make`'s own `T`.
///
/// Type preservation, on the same source: the callers keep their parameter,
/// also where they spread a list into the rest arguments. The bound
/// `IntoSmeltUnknown` names a conversion, not an erased value.
#[test]
fn a_list_of_the_callers_type_parameter_is_typed() -> TestResult {
    let program = verified_program("forwarded_list_arguments", &[])?;
    for name in ["make", "pick", "forward", "ahead"] {
        let function = generated_fn(&program, name)?;
        let mut words = function.split(|at: char| !at.is_alphanumeric() && at != '_');
        ensure(
            !words.any(|word| word == "SmeltUnknown"),
            format!("`{name}` erases the list it passes:\n{function}"),
        )?;
    }
    Ok(())
}

/// An untyped value given to a plain `items: unknown[]` is that list: only a rest
/// parameter gathers its arguments into one.
#[test]
fn an_untyped_argument_at_a_list_is_the_list() -> TestResult {
    verify_node_parity("untyped_list_arguments")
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

/// A list literal takes the element type the call resolves, so `join(wide,
/// [1])` on a `(number | string)[]` writes the caller's own list.
#[test]
fn a_list_literal_has_the_type_of_the_call() -> TestResult {
    verify_node_parity("list_literals_at_the_call")
}

/// A method that writes a list it is given writes the caller's list, whether
/// it stores the elements at the class's type parameter, its own, `unknown` or
/// a union.
#[test]
fn methods_write_the_callers_list() -> TestResult {
    verify_node_parity("lists_written_by_methods")
}

/// `f(...items)` hands `f` a new array: what `f` writes to its rest parameter,
/// or keeps of it, is not the caller's list.
#[test]
fn a_spread_list_is_the_callees_own() -> TestResult {
    verify_node_parity("spread_lists_are_copied")
}

/// A parameter declared `Iterable<T> | readonly T[]` takes the elements of
/// whatever iterates (a `Set`, a `Map`, a string, a generator, a typed array, an
/// object or an instance with a `[Symbol.iterator]`), in a direct call and in one
/// through a function value.
#[test]
fn iterables_or_arrays() -> TestResult {
    verified_program("iterables_or_arrays", &[]).map(drop)
}

/// A binding, a result, a parameter property and an optional parameter of that
/// type take them too; a variable narrowed to an array stores a string whole.
#[test]
fn iterables_or_arrays_at_slots() -> TestResult {
    verified_program("iterables_or_arrays_at_slots", &[]).map(drop)
}

/// Behaviour, against Node: `f.apply(undefined, list)` in a program with nothing
/// else untyped. It was refused with an internal error.
#[test]
fn a_typed_program_applies_a_function_to_a_list() -> TestResult {
    verified_program("typed_functions_applied_to_a_list", &[]).map(drop)
}
