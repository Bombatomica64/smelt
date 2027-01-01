//! Functions, classes and aliases generic over a `TypeVarTuple`, and the
//! starred tuples their bodies are written with.

use crate::common::{TestResult, ensure};

use super::class_methods_across_modules::verified_modules;
use crate::verified_program;

/// Behaviour, against `CPython`: `*args: *Ts` with none, one and more items,
/// `tuple[A, *Ts]` parameters and results, `Callable[[*Ts], R]` given
/// functions, builtins and lambdas, async functions, aliases, `Unpack`.
///
/// Types: a form of the function for each number of items, generic over each. No
/// call binds by what a function is described with, so none is described.
#[test]
fn type_var_tuple_functions() -> TestResult {
    let program = verified_program("type_var_tuple_functions")?;
    ensure(
        program.contains("(a__0: Ts__0) -> (Ts__0,)"),
        format!("the items of `*a: *Ts` are not parameters of their types:\n{program}"),
    )?;
    ensure(
        !program.contains("described"),
        "a function is described, and no call reads it",
    )
}

/// Behaviour, against `CPython`: classes generic over a `TypeVarTuple`, whose
/// methods take and give the items, with other type parameters before and
/// after, subclasses at written types, and a class beside a `@property`.
///
/// Types: an instance is generic over the tuple of its items.
#[test]
fn type_var_tuple_classes() -> TestResult {
    let program = verified_program("type_var_tuple_classes")?;
    ensure(
        program.contains("(self_: &RowTvClass<(Ts__0, Ts__1)>"),
        format!("`Row[*Ts]` is not generic over its tuple:\n{program}"),
    )
}

/// Behaviour, against `CPython`: `f(*t)`, `(*t, x)`, `[*t]`, slices with a
/// step and loops, where `t` is a tuple whose items have several types.
#[test]
fn tuples_of_known_items() -> TestResult {
    verified_program("tuples_of_known_items").map(|_| ())
}

/// Behaviour, against `CPython`: such functions, classes and aliases of
/// another module, whose bodies read the names of theirs.
#[test]
fn definitions_generic_over_a_tuple() -> TestResult {
    verified_modules("definitions_generic_over_a_tuple")
}
