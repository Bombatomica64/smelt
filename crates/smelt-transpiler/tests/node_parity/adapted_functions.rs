//! A function called through another function type, as a value of its own, lent
//! to a call, or erased.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// Each argument reaches the parameter JavaScript binds it to, whichever side
/// has a rest list: read from the slot's list, collected into the function's,
/// or left out, where an optional parameter is `undefined` and a defaulted one
/// its default. A function that throws is stored in a `void` slot, which keeps
/// its own result type.
///
/// Planted, each alone: an element or a tail read from the start of the list, a
/// list collected one argument late, a slot that takes the result type of the
/// throwing function it holds (E0308).
#[test]
fn adapted_arguments_of_every_shape() -> TestResult {
    verify_node_parity("adapted_arguments_of_every_shape")
}

/// The same for functions inside a list, a record and a dictionary, which are
/// adapted one by one. They were left as they are and did not compile (E0308).
#[test]
fn adapted_rest_callbacks_in_containers() -> TestResult {
    verify_node_parity("adapted_rest_callbacks_in_containers")
}

/// An erased call passes every argument it has, also to a function seen through
/// a type with fewer parameters inside a list, which is still the same function.
/// Planted: an adapter tied to the function by its identity only.
#[test]
fn adapted_narrowed_callback_called_erased() -> TestResult {
    let program = verified_program("adapted_narrowed_callback_called_erased", &[])?;
    ensure(
        program.contains("smelt_register_narrowed_callable(&smelt_adapted"),
        format!("the adapter names the whole function:\n{program}"),
    )
}

/// Calling an async function starts it, also where its promise is dropped: its
/// body runs to the first `await` before the call returns. An adapter that
/// called it in a job did not compile where the slot keeps it (E0525), and
/// started it a turn late where it is lent. That nobody handles its rejection
/// is a row of `UNCAUGHT_PROGRAMS`, which an adapter that awaits the promise
/// fails.
#[test]
fn adapted_async_callback_as_void() -> TestResult {
    verify_node_parity("adapted_async_callback_as_void")
}

/// A callback inside a tuple that a generic function answers takes its argument
/// the way the function wrote it, at every type the function is called at: no
/// one adapts it on the way (`stored_callables`).
#[test]
fn adapted_callback_in_returned_tuple() -> TestResult {
    verify_node_parity("adapted_callback_in_returned_tuple")
}

/// The same for the list of callbacks a generic function is given, which it
/// adds to, and for one it may answer. Planted, for both tests: only classes
/// store functions by reference (E0308).
#[test]
fn adapted_callbacks_of_generic_containers() -> TestResult {
    verify_node_parity("adapted_callbacks_of_generic_containers")
}

/// An argument an erased call leaves out is `undefined`, and a callback a
/// function passes on as `unknown` is one it owns. Planted, each alone: `null`
/// for the argument left out, and a callback that is only borrowed.
#[test]
fn adapted_erased_calls() -> TestResult {
    verify_node_parity("adapted_erased_calls")
}

/// An erased call of a generic method passes erased values: the call is what
/// would fix the method's own type parameter, so nothing is left for Rust to
/// find it by (E0283). A generic class has fixed its own. The other side, a
/// function value whose type only Rust knows, is `members_through_erased_views`.
#[test]
fn adapted_generic_methods_called_erased() -> TestResult {
    verify_node_parity("adapted_generic_methods_called_erased")
}

/// Behaviour, against Node: a callback handed to a function that holds it
/// untyped is called once per call and stays the same function, whether it is
/// optional, answers a list, or takes and gives an optional value.
///
/// Types: the function that hands it over keeps its own type parameter.
///
/// Planted: the callback's type read with the callee's type parameters (E0308).
#[test]
fn callbacks_at_the_callee_type() -> TestResult {
    let program = verified_program("callbacks_at_the_callee_type", &[])?;
    for name in [
        "end_a",
        "end_c",
        "end_default",
        "end_many",
        "end_maybe",
        "end_of_minute",
    ] {
        ensure(
            program.contains(&format!("fn {name}<")),
            format!("`{name}` is not generic:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a recursion that calls a generic function at a type
/// built from its own parameter ends, as it does in JavaScript.
///
/// Types: such a parameter is erased, and one the recursion passes on as it is
/// stays generic.
#[test]
fn growing_recursions() -> TestResult {
    let program = verified_program("growing_recursions", &[])?;
    ensure(
        program.contains("fn last<T") && !program.contains("fn depth<"),
        format!("wrong type parameters in:\n{program}"),
    )
}

/// Behaviour, against Node: a callback given to a recursion at a larger type
/// changes the caller's own list, which its adapter keeps at the type of the
/// callback.
#[test]
fn growing_recursion_shares_its_list() -> TestResult {
    let program = verified_program("growing_recursion_shares_its_list", &[])?;
    ensure(
        program.contains("::std::clone::Clone::clone(&smelt_list)"),
        format!("the adapter keeps no list in:\n{program}"),
    )
}

/// Behaviour, against Node: a callback whose parameter is of the bound and
/// whose result is of a class under it, and one of that class alone.
#[test]
fn callbacks_of_a_bounded_parameter() -> TestResult {
    verify_node_parity("callbacks_of_a_bounded_parameter")
}

/// Behaviour, against Node: `class Kennel<D extends Dog> extends Stack<D>` held
/// at a `Stack<T>`, erased, taken back and printed is the same `Kennel`.
///
/// Rule: where the class above is named at a parameter without the bound, such a
/// subclass is named at the types the program gives it.
#[test]
fn bounded_subclasses_at_a_base() -> TestResult {
    verified_program("bounded_subclasses_at_a_base", &[]).map(drop)
}

/// Behaviour, against Node: a dictionary handed to an untyped function is the object
/// the caller holds, by itself, absent, in a list or in a record, and whether the
/// function writes it at once, writes it later or only reads it.
#[test]
fn dictionaries_handed_to_untyped_functions() -> TestResult {
    verified_program("dictionaries_handed_to_untyped_functions", &[]).map(drop)
}

/// Behaviour, against Node: a dictionary an untyped function answers is the object the
/// function holds. Each way of answering is a program of its own, because one of them
/// makes the dictionaries of the whole program shared.
#[test]
fn dictionaries_answered_by_untyped_functions() -> TestResult {
    for program in [
        "dictionaries_answered_by_untyped_functions",
        "dictionaries_promised_by_untyped_functions",
        "dictionaries_yielded_by_untyped_functions",
    ] {
        verified_program(program, &[])?;
    }
    Ok(())
}

/// Rule: a function is one function on both sides of an untyped value, and every
/// place that converts one calls the same two runtime functions for it.
///
/// Behaviour, against Node: `===`, `length`, `name`, own properties, `this`, optional
/// and rest parameters, what it throws, and functions in records, lists and callable
/// objects, after one trip through `any` and after two.
#[test]
fn functions_there_and_back() -> TestResult {
    let program = verified_program("functions_there_and_back", &[])?;
    ensure(
        !program.contains("smelt_origin_identity"),
        format!("a conversion of a function is written out:\n{program}"),
    )
}

/// Rule: a function type that answers `void` takes a function that answers anything, and
/// a call that is read gives what the function returned. It printed `undefined`.
///
/// Behaviour, against Node: calls of constants, parameters, methods and list items at such
/// a type, and of functions that hand such an answer on.
#[test]
fn answers_of_void_functions() -> TestResult {
    verify_node_parity("answers_of_void_functions")
}

/// An executor that takes `resolve` and `reject` as functions whose answer is read
/// reads `undefined` from both.
#[test]
fn settlers_whose_answer_is_read() -> TestResult {
    verify_node_parity("settlers_whose_answer_is_read")
}

/// A `void` method overridden by one that answers a value runs the override; the crate
/// did not compile. The answer is dropped, so it is not erased.
#[test]
fn void_methods_overridden_unread() -> TestResult {
    let program = verified_program("void_methods_overridden_unread", &[])?;
    ensure(
        !program.contains("SmeltUnknown"),
        "an answer nobody reads is dropped at its own type",
    )
}

/// `words?.look(1)` of a method the class inherits answers and throws as `words.look(1)`.
#[test]
fn inherited_methods_called_through_an_optional_chain() -> TestResult {
    verified_program("inherited_methods_called_through_an_optional_chain", &[]).map(drop)
}

/// A call at the subclass's own type runs its method, whose answer the slot of the
/// base's `void` method has no room for.
#[test]
fn void_methods_overridden_by_every_kind() -> TestResult {
    verified_program("void_methods_overridden_by_every_kind", &[]).map(drop)
}

/// Where the program reads what a `void` method answers, it is the override's value.
#[test]
fn void_methods_overridden_with_an_answer() -> TestResult {
    verified_program("void_methods_overridden_with_an_answer", &[]).map(drop)
}
