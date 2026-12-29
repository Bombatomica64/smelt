//! How the arguments of a call reach `*args`, `**kwargs` and defaults, where
//! the program says it and where only the run does.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Fail unless `program` declares each of `signatures`.
fn ensure_signatures(program: &str, signatures: &[&str]) -> TestResult {
    for signature in signatures {
        ensure(
            program.contains(signature),
            format!("no `{signature}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: `*args` and `tuple[T, ...]` print, compare,
/// order, hash and concatenate as a tuple, and are read as a list is.
///
/// Type preservation: the tuple keeps the type of its items.
#[test]
fn a_tuple_of_any_length_is_a_typed_tuple() -> TestResult {
    let program = verified_program("tuple_of_any_length")?;
    ensure_signatures(
        &program,
        &[
            "fn f(args: &SmeltPyTuple<SmeltPyInt>)",
            "fn none(xs: SmeltPyTuple<String>) -> SmeltPyTuple<String>",
            "fn pick(t: Option<SmeltPyTuple<SmeltPyInt>>) -> SmeltPyInt",
        ],
    )
}

/// Behaviour, against `CPython`: such a tuple in an attribute, a dataclass, a
/// module variable, a container, a union, and rebound by `+=`.
#[test]
fn a_tuple_of_any_length_is_stored_as_one() -> TestResult {
    let program = verified_program("tuple_of_any_length_stored")?;
    ensure_signatures(
        &program,
        &["fn new(xs: SmeltPyTuple<SmeltPyInt>, ys: Option<SmeltPyTuple<String>>"],
    )
}

/// Behaviour, against `CPython`: `f(*xs, **names)` binds what the run passes,
/// or raises the `TypeError` `CPython` raises, for functions, methods and
/// constructors.
///
/// Type preservation: the parameters keep the types they declare.
#[test]
fn a_call_is_bound_when_it_runs() -> TestResult {
    let program = verified_program("calls_bound_at_run_time")?;
    ensure_signatures(
        &program,
        &[
            "fn g(a: SmeltPyInt, b: SmeltPyInt, k: SmeltPyInt, j: SmeltPyInt) -> String",
            "fn target(a: SmeltPyInt, b: Option<SmeltPyInt>, z: Option<SmeltPyInt>, r: &SmeltPyTuple<SmeltPyInt>) -> String",
        ],
    )
}

/// Behaviour, against `CPython`: a function, method or class with no parameters
/// refuses the arguments a call gives it at run time.
#[test]
fn a_call_of_nothing_with_arguments_raises() -> TestResult {
    verified_program("calls_bound_without_parameters").map(drop)
}

/// Behaviour, against `CPython`: the receiver is evaluated before the arguments
/// of a method that has no parameter for them.
#[test]
fn a_receiver_comes_before_arguments_nothing_takes() -> TestResult {
    verified_program("calls_bound_after_the_receiver").map(drop)
}

/// Behaviour, against `CPython`: keywords in any order, after `*args`, spread
/// from a dictionary, passed twice, or named as a positional-only parameter.
#[test]
fn keywords_reach_their_parameters_or_kwargs() -> TestResult {
    let program = verified_program("keywords_spread")?;
    ensure_signatures(
        &program,
        &["fn pk(a: SmeltPyInt, kw: &SmeltRecord<String, SmeltPyInt>) -> String"],
    )
}

/// Behaviour, against `CPython`: a default is evaluated once, where the lambda
/// or function is made, so `lambda i=i: i` keeps the `i` of its iteration, and
/// a mutable one is shared by the calls.
#[test]
fn a_default_is_evaluated_where_its_function_is_made() -> TestResult {
    verified_program("callable_defaults").map(drop)
}

/// Behaviour, against `CPython`: methods, class methods and bound methods take
/// `*args` and `**kwargs`, and a call through a protocol takes its keywords.
///
/// Type preservation: the protocol is a typed function.
#[test]
fn members_and_protocols_take_every_form_of_argument() -> TestResult {
    let program = verified_program("variadic_members")?;
    ensure_signatures(
        &program,
        &["fn call(fn_: &dyn Fn(SmeltPyInt, Option<SmeltPyInt>, Option<String>) -> String)"],
    )
}

/// Behaviour, against `CPython`: `print(*xs)`, and `a, b = xs` of a list or a
/// tuple of any length, with the `ValueError` of another length.
#[test]
fn items_are_spread_into_print_and_unpacked() -> TestResult {
    verified_program("items_spread_and_unpacked").map(drop)
}

/// Behaviour, against `CPython`: a function with `*rest` passed where a protocol
/// describes one, and a method given a tuple or a set for an `Iterable`. An
/// `*args` with no annotation holds any value.
#[test]
fn a_protocol_passes_the_items_it_received() -> TestResult {
    let program = verified_program("protocols_with_items")?;
    ensure_signatures(
        &program,
        &["fn log(text: &String, level: Option<SmeltPyInt>, rest: &SmeltPyTuple<SmeltPyInt>)"],
    )
}

/// Behaviour, against `CPython`: `__exit__(self, *args)` receives three `None`
/// when its block ends without an exception.
#[test]
fn exit_receives_three_arguments() -> TestResult {
    verified_program("exit_takes_items").map(drop)
}

/// Behaviour, against `CPython`: two instances of a dataclass that stores
/// functions, held as `Any`, are equal when they store the same functions.
#[test]
fn a_dataclass_of_functions_is_compared_as_any() -> TestResult {
    verified_program("functions_held_as_any").map(drop)
}

/// Behaviour, against `CPython`: a computed `sep` or `end` of `print` runs once,
/// after the arguments, however many the text has.
#[test]
fn print_computes_its_separator_once() -> TestResult {
    verified_program("print_computed_separator").map(drop)
}

/// Behaviour, against `CPython`: `"{}{a}".format(*xs, **names)` formats what the
/// run passes, and raises `IndexError`, `KeyError` or `TypeError` as it does.
#[test]
fn format_takes_items_and_names_known_at_run_time() -> TestResult {
    verified_program("format_items_spread").map(drop)
}

/// Behaviour, against `CPython`: `f(*xs)` where `f` is a parameter, a variable,
/// a field, an item of a list or of a dictionary: the function it holds takes
/// its own defaults, `*args` and keywords, or raises the error that names it.
///
/// Type preservation: the parameter is the function type it declares.
#[test]
fn a_function_value_binds_what_it_is_called_with() -> TestResult {
    let program = verified_program("calls_bound_by_value")?;
    ensure_signatures(
        &program,
        &[
            "fn call(f: ::std::rc::Rc<dyn Fn(SmeltPyInt, SmeltPyInt) -> SmeltPyInt>, xs: &SmeltList<SmeltPyInt>)",
        ],
    )
}

/// Behaviour, against `CPython`: the same for a function kept in a dataclass, a
/// generic class or an `Any`, passed on, chosen, wrapped or left out.
#[test]
fn a_stored_function_binds_what_it_is_called_with() -> TestResult {
    verified_program("calls_bound_by_stored_value").map(drop)
}

/// Behaviour, against `CPython`: generic functions, `async` ones, `float` and
/// list parameters, a lambda's default evaluated once, and builtins.
#[test]
fn a_function_value_binds_values_of_every_type() -> TestResult {
    verified_program("calls_bound_by_typed_value").map(drop)
}

/// Behaviour, against `CPython`: a call that does not fit a coroutine or a
/// generator raises where it is made, before the value it answers is used.
#[test]
fn a_coroutine_is_bound_where_it_is_called() -> TestResult {
    verified_program("calls_bound_before_a_coroutine").map(drop)
}

/// Behaviour, against `CPython`: another name of a function, in a function or a
/// module, takes what the function does.
#[test]
fn another_name_of_a_function_binds_as_it_does() -> TestResult {
    verified_program("calls_bound_through_alias").map(drop)
}

/// Behaviour, against `CPython`: a tuple of any length is a tuple wherever a
/// value of no static type holds it: an operand of `or`, a keyword, an item, a
/// default, an argument of an exception.
#[test]
fn a_tuple_held_as_any_is_a_tuple() -> TestResult {
    verified_program("tuples_held_as_any")?;
    verified_program("tuples_in_fields_and_answers").map(drop)
}

/// Behaviour, against `CPython`: a dataclass that keeps functions in a
/// dictionary, a list, a tuple or an optional, an iterator or a task, compared
/// where its type is not known.
#[test]
fn a_dataclass_of_containers_is_compared_as_any() -> TestResult {
    verified_program("containers_of_functions_held_as_any")?;
    verified_program("tasks_held_as_any").map(drop)
}

/// Behaviour, against `CPython`: a program that gives `len`, `list` or
/// `ValueError` to something of its own unpacks and spreads as any other.
#[test]
fn unpacking_does_not_read_the_names_the_program_rebinds() -> TestResult {
    verified_program("builtins_rebound").map(drop)
}

/// Each lambda takes its parameter type from the variadic item annotation.
#[test]
fn variadic_callbacks_receive_their_declared_argument_types() -> TestResult {
    crate::verify_python_parity("variadic_callbacks")
}
