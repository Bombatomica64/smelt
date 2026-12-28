//! Programs of generic functions and classes, many to a fixture: a name two of
//! them bind carries the program's own suffix.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The functions of `program` that take or give a value of no static type.
/// The bounds of a type parameter name the conversions, not such a value.
fn erased_functions(program: &str) -> Vec<&str> {
    program
        .lines()
        .filter_map(|line| line.strip_prefix("pub(crate) fn "))
        .filter(|signature| {
            let typed = signature
                .replace("IntoSmeltUnknown", "")
                .replace("SmeltFromUnknown", "");
            typed.contains("SmeltUnknown")
        })
        .filter_map(|signature| signature.split(['<', '(']).next())
        .collect()
}

/// Checks the output of fixture `name` against `CPython`, and that of its
/// functions only `erased` take or give a value of no static type.
fn typed_program(name: &str, erased: &[&str]) -> TestResult {
    let program = verified_program(name)?;
    let found = erased_functions(&program);
    ensure(
        found == erased,
        format!("{name}: {found:?} are erased, not {erased:?}"),
    )
}

/// Behaviour, against `CPython`: a builtin, a class, a bound, a static and an
/// unbound method, a callable instance and a `partial` passed where a callable
/// is wanted. The receiver and what a `partial` holds are those of the moment
/// it is made. Types: only a callable at `T` held in a list or an optional
/// is still erased.
#[test]
fn callables_named_as_values() -> TestResult {
    typed_program("generic_callables_named_as_values", &["fs", "opt"])
}

/// Behaviour, against `CPython`: lambdas before and after what they receive, by
/// keyword, at a method, returned, handed on and async; arguments run in the
/// order they are written in.
#[test]
fn lambdas_take_their_types_from_the_call() -> TestResult {
    typed_program("generic_lambdas", &["hof_hof_lam", "hof_hof_named"])
}

/// Behaviour, against `CPython`: a lambda that a generic function lends its
/// items reads them under every operator of their type: whole numbers of any
/// size, text, tuples, sets, lists, dictionaries and optionals.
#[test]
fn lambdas_read_the_items_they_are_lent() -> TestResult {
    typed_program("generic_lent_values", &[])
}

/// Behaviour, against `CPython`: arguments of several types keep each value as
/// it is (`pair(1, 2.5)` is `[1, 2.5]`); defaults of type parameters; `*args`
/// and `**kwargs` of a type parameter, and unpacked arguments.
#[test]
fn slots_and_joins() -> TestResult {
    typed_program("generic_slots_and_joins", &[])
}

/// Behaviour, against `CPython`: aliases with parameters, recursive functions
/// and classes, generic dataclasses, and the collections of a type parameter.
#[test]
fn aliases_and_classes() -> TestResult {
    typed_program("generic_aliases_and_classes", &[])
}

/// A `partial` holds the variables it names, and every argument of a generic
/// call is evaluated once, in the order written.
///
/// Behaviour, against `CPython`: a local and a module variable bound again
/// between the `partial` and its call, or by a later argument of the same
/// call; a keyword value that the partial's own call changes, with the
/// keyword given again; a tuple unpacked before an argument that rebinds it; a
/// narrowed variable that a later argument clears; the receiver of a method
/// passed as a value.
///
/// Planted defects (2026-12-26, restored after): a partial keeping the name of
/// a variable, and a held keyword value read after the call's own arguments,
/// each fail this test.
#[test]
fn generic_argument_order() -> TestResult {
    typed_program("generic_argument_order", &[])
}

/// Behaviour, against `CPython`: generators and deques of a type parameter,
/// with a yielded list and a kept one that the caller changes afterwards.
/// Neither reads an item, so every function is generic.
#[test]
fn generators_and_deques_hand_items_on() -> TestResult {
    typed_program("generic_generators_and_deques", &[])
}

/// Recursions that call a generic function at a type built from its own
/// parameter, alone and in turns: rustc would copy them without end.
#[test]
fn growing_recursions() -> TestResult {
    typed_program("growing_recursions", &["depth", "even", "odd"])
}
