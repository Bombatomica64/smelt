//! Functions inside functions, decorators, and functions and classes generic
//! over a `ParamSpec`: programs that lower as the code a person writes for
//! them, with no value of no static type.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: nested functions of several statements,
/// generators and async functions, `nonlocal`, recursion and mutual recursion,
/// defaults evaluated once at the `def`, keyword calls, keyword-only
/// parameters after `*args`, closures made in a loop, and generic functions
/// inside functions and methods.
///
/// Types: a generic function inside another is a function of the module, called
/// at each type.
///
/// Planted defects (2026-12-26, restored after): a default evaluated at each
/// call, a moved function without the parameters it reads, an `lru_cache`
/// ignored, and a hit that keeps its place in the cache each fail this test.
#[test]
fn nested_functions() -> TestResult {
    let program = verified_program("nested_functions")?;
    ensure(
        program.contains("fn wrap__smelt_of_outer_ng1<T: "),
        format!("`wrap` is not a function of the module:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a decorator runs once, where the `def`
/// stands, with what it prints and registers; calls keep their keywords and
/// defaults; factories, stacked decorators, methods and nested functions;
/// `__name__` with and without `functools.wraps`; the decorated function is
/// the value its decorator answered.
///
/// Planted defects (2026-12-26, restored after): `wraps` ignored and a nested
/// decorator dropped each fail this test.
#[test]
fn typed_decorators() -> TestResult {
    let program = verified_program("typed_decorators")?;
    ensure(
        !program.contains("smelt_original"),
        format!("a typed decorator ran at build time:\n{program}"),
    )
}

/// Behaviour, against `CPython`: `ParamSpec` functions called with functions,
/// builtins, methods, classes and lambdas; defaults left out and passed by
/// keyword; `Concatenate`; async; classes generic over a `ParamSpec` with
/// `__call__` and a list of listeners.
///
/// Types: every instance takes the parameters of its callable.
///
/// Planted defects (2026-12-26, restored after): parameters always passed as
/// if required fail this test.
#[test]
fn param_spec_functions() -> TestResult {
    let program = verified_program("param_spec_functions")?;
    ensure(
        program.contains("TaskPsc<(String,), R>"),
        format!("`Task[P, R]` is not generic over its arguments:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a `NamedTuple` and a class with `__slots__` in
/// the module of a `@dataclass`.
#[test]
fn named_tuples_beside_a_dataclass() -> TestResult {
    verified_program("named_tuples_beside_a_dataclass").map(|_| ())
}

/// Behaviour, against `CPython`: calls of one nested function in several branches that
/// leave out the same arguments. The value of a default was made in the first branch
/// only, and the program was refused ("MIR is invalid after lowering").
#[test]
fn nested_defaults_in_branches() -> TestResult {
    verified_program("nested_defaults_in_branches").map(drop)
}
