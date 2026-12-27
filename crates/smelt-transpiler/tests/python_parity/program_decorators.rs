//! Decorators that a program writes as classes, methods of instances and
//! functions of other modules, and calls of what a call answered.

use super::class_methods_across_modules::verified_modules;
use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `@Class`, `@Class(..)` and `@instance` with a
/// `__call__`, factories that answer an instance, decorators of both kinds
/// stacked, dataclasses; a decorated function that calls itself; attributes of
/// what the name holds after its decorators.
///
/// Types: the name is a variable of the class its decorator answers.
#[test]
fn decorators_that_answer_instances() -> TestResult {
    let program = verified_program("decorators_that_answer_instances")?;
    ensure(
        program.contains("RefCell<Counted<(SmeltPyInt, SmeltPyInt), SmeltPyInt>>"),
        format!("`@Counted` over `add` is no `Counted` of its parameters:\n{program}"),
    )
}

/// Behaviour, against `CPython`: `@app.route` and `@app.route(..)`, on
/// functions and async functions, of classes generic over what they take, with
/// answers of another type than the function's own.
#[test]
fn decorators_of_instances() -> TestResult {
    verified_program("decorators_of_instances").map(drop)
}

/// Behaviour, against `CPython`: the same decorators, `lru_cache` and `cache` on
/// functions declared inside functions; each run of the outer function has its
/// own.
#[test]
fn decorators_inside_functions() -> TestResult {
    verified_program("decorators_inside_functions").map(drop)
}

/// Behaviour, against `CPython`: a call of what a call answered, given
/// functions and lambdas; methods whose closures hold closures, called through
/// a subclass that says what the class is generic over.
#[test]
fn callables_answered_by_calls() -> TestResult {
    verified_program("callables_answered_by_calls").map(drop)
}

/// Behaviour, against `CPython`: decorators written in another module, by name
/// and through the module, and calls with keywords from a third.
#[test]
fn decorators_of_other_modules() -> TestResult {
    verified_modules("decorators_of_other_modules")
}

/// Behaviour, against `CPython`: instances with a `__call__` that are variables
/// of another module.
#[test]
fn instances_of_other_modules() -> TestResult {
    verified_modules("instances_of_other_modules")
}
