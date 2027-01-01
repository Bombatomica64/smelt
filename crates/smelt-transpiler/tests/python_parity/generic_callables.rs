//! Calls of generic functions whose type parameters occur inside callables.

use std::fs;

use crate::common::{BUILD, TempProject, TestResult, ensure, generated_fn, smelt_in};
use crate::verified_program;

/// How each function of the fixture must be emitted: its declaration's start,
/// and its parameters and result.
const SIGNATURES: &[(&str, &str)] = &[
    (
        "check<T: ",
        "F0: Fn(&T) -> bool + ?Sized>(value: T, pred: &F0) -> bool",
    ),
    (
        "twice<T: ",
        "F0: Fn(&T) -> T + ?Sized>(value: T, step: &F0) -> T",
    ),
    (
        "apply<T: ",
        "F0: Fn(&T) -> U + ?Sized>(function: &F0, value: T) -> U",
    ),
    (
        "compose<T: ",
        "F0: Fn(&T) -> U + ?Sized, F1: Fn(&U) -> V + ?Sized>(inner: &F0, then: &F1, value: T) -> V",
    ),
    (
        "outer<T: ",
        "F0: Fn(&T) -> bool + ?Sized>(value: T, label: String, pred: &F0) -> bool",
    ),
    (
        "by_alias<T: ",
        "F0: Fn(&T) -> bool + ?Sized, F1: Fn(&T) -> T + ?Sized>(value: T, pred: &F0, step: &F1) -> bool",
    ),
    (
        "by_declared_alias<T: ",
        "F0: Fn(&T) -> U + ?Sized>(value: T, mapper: &F0) -> U",
    ),
    (
        "by_int_alias(",
        "pred: &dyn Fn(SmeltPyInt) -> bool) -> bool",
    ),
    (
        "quoted<T: ",
        "F0: Fn(&T) -> bool + ?Sized>(value: T, pred: &F0) -> bool",
    ),
    (
        "declared<Item: ",
        "F0: Fn(&Item) -> bool + ?Sized>(value: Item, pred: &F0) -> bool",
    ),
    (
        "constrained<Text: ",
        "F0: Fn(&Text) -> String + ?Sized>(value: Text, show: &F0) -> String",
    ),
    (
        "scan<T: ",
        "F0: Fn(&T) -> bool + ?Sized>(items: &SmeltList<T>, pred: &F0, limit: Option<SmeltPyInt>) -> SmeltList<T>",
    ),
    (
        "mapped<T: ",
        "F0: Fn(&T) -> U + ?Sized>(function: &F0, values: &SmeltPyTuple<T>) -> SmeltList<U>",
    ),
    (
        "both<T: ",
        "F0: Fn(&T) -> String + ?Sized>(left: T, right: T, describe: &F0) -> String",
    ),
    ("first<T: ", "(items: &SmeltList<T>) -> Result<T, "),
];

/// What a call binds a type parameter to applies to every occurrence of the
/// parameter in the declaration, the parameters and result of a `Callable`
/// included (`check(value: T, pred: Callable[[T], bool])` called as `check(2,
/// positive)`).
///
/// Behaviour, against `CPython`: two instantiations in one program, a callback
/// returning `T`, callable aliases (assigned, `TypeAlias`, PEP 695, and an
/// alias of an alias), quoted annotations, a constrained `TypeVar`, defaults
/// of the generic function and of the callback, an exception the callback
/// raises, an argument of a subclass, and a `T` that is `int | float`. A
/// generic callback keeps a type parameter of its own, whether or not it is
/// spelled like the callee's.
///
/// Type preservation: each function is emitted generic, its value and its
/// callable over the same parameter, and no callable takes an erased value.
/// Planted defect (2026-12-22, restored after): leaving callables out of
/// `instantiate` has every generic call of the fixture refused.
#[test]
fn generic_callables() -> TestResult {
    let program = verified_program("generic_callables")?;
    for (function, signature) in SIGNATURES {
        let declaration = format!("pub(crate) fn {function}");
        ensure(
            program
                .lines()
                .any(|line| line.starts_with(&declaration) && line.contains(signature)),
            format!("`{function}` is not emitted as `{signature}`:\n{program}"),
        )?;
    }
    let numbers = generated_fn(&program, "numbers")?;
    ensure(
        !numbers.contains("smelt_unknown"),
        format!("`numbers` passes its `int | float` without erasing it:\n{numbers}"),
    )
}

/// A call whose arguments disagree about a type parameter is still refused:
/// a callback over another type, in either argument order and against a second
/// value, a callback returning another type, and a value or callback outside a
/// constrained `TypeVar`.
#[test]
fn disagreeing_generic_calls_are_refused() -> TestResult {
    let declarations = r#"
from typing import Callable, TypeVar

T = TypeVar("T")
Text = TypeVar("Text", int, str)


def check(value: T, pred: Callable[[T], bool]) -> bool:
    return pred(value)


def check_last(pred: Callable[[T], bool], value: T) -> bool:
    return pred(value)


def check_all(values: list[T], pred: Callable[[T], bool]) -> bool:
    return pred(values[0])


def twice(value: T, step: Callable[[T], T]) -> T:
    return step(step(value))


def constrained(value: Text, show: Callable[[Text], str]) -> str:
    return show(value)


def short(text: str) -> bool:
    return len(text) < 3


def shown(n: int) -> str:
    return str(n)


def rounded(x: float) -> str:
    return str(x)


numbers: list[int] = [1]
"#;
    for call in [
        "check(2, short)",
        "check_last(short, 2)",
        "check_all(numbers, short)",
        "twice(numbers[0], shown)",
        "constrained(1.5, rounded)",
        "constrained(\"a\", shown)",
    ] {
        let project = TempProject::new()?;
        let root = project.path();
        fs::create_dir_all(root.join("src"))?;
        fs::write(
            root.join("src/main.py"),
            format!("{declarations}print({call})\n"),
        )?;
        fs::write(
            root.join("Smelt.toml"),
            "[project]\nname = \"refused\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"refused\"\nbuild = false\n",
        )?;
        let Err(refusal) = smelt_in(root, BUILD) else {
            return Err(format!("`{call}` must be refused").into());
        };
        let reported = refusal.to_string();
        ensure(
            reported.contains("invalid-argument-type") && reported.contains("src/main.py"),
            format!("`{call}` is refused at the argument, by type: {reported}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a generic function that changes several of its
/// arguments: a list of `T` next to a dict of `T`, a dict of lists of `T`, a
/// list of `str` and an object, called with the caller's own values and with
/// its own parameters passed on. The caller sees every change.
///
/// Type preservation: the functions stay generic, and each argument is lent.
#[test]
fn a_generic_call_lends_every_argument_it_changes() -> TestResult {
    let program = verified_program("generic_mutable_arguments")?;
    for name in ["store", "three", "both"] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}<")),
            format!("`{name}` is no longer generic"),
        )?;
    }
    ensure(
        program.contains("&mut index, &mut words)"),
        "a changed argument is not lent",
    )
}

/// Behaviour, against `CPython`: the arguments of a class's `ParamSpec` passed
/// by name to its methods and to the instance, from a module, a function, an
/// attribute and a call, with defaults left out, each evaluated as written.
///
/// Types: the class keeps its parameters, the arguments as one tuple.
#[test]
fn param_spec_arguments_by_name() -> TestResult {
    let program = verified_program("param_spec_arguments_by_name")?;
    ensure(
        program.contains("struct Task<P") && program.contains("struct Keyed<R"),
        format!("a class lost its type parameters:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a function generic on its own, returned,
/// stored, listed and passed as a protocol whose `__call__` is generic.
/// Types: the protocol holds the function, and each call has a type of its own.
#[test]
fn protocols_of_generic_functions() -> TestResult {
    verified_program("returned_generic_function")?;
    let program = verified_program("protocols_of_generic_functions")?;
    ensure(
        program.contains("fn pick(is_loud: bool) -> Same") && program.contains("struct Tagged<K"),
        format!("a protocol lost its type in:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a function given for a union of a callable, a
/// lambda given to a class, and a function of a constrained type variable given
/// as a value.
#[test]
fn functions_at_declared_types() -> TestResult {
    let program = verified_program("functions_at_declared_types")?;
    ensure(
        program.contains("struct Rule<T") && program.contains("struct Source<T"),
        format!("a class lost its type parameter in:\n{program}"),
    )
}
