//! `with` and `async with`: `__exit__` runs once on every way out of the block.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: the end of the block, `return`, `break`,
/// `continue` and an exception each run `__exit__` once, the managers of one
/// `with` in reverse order. A true answer ends the exception.
#[test]
fn exit_runs_on_every_way_out() -> TestResult {
    verified_program("managers_on_every_way_out").map(drop)
}

/// Behaviour, against `CPython`: `__exit__` receives the class, the exception
/// and a traceback, or three `None`. The first two are typed values.
#[test]
fn exit_receives_the_exception() -> TestResult {
    let program = verified_program("managers_that_see_the_exception")?;
    ensure(
        program.contains(
            "fn __exit__(&self, kind: Option<SmeltPyExceptionClass>, value: Option<SmeltPyException>, tb: Option<SmeltPyTraceback>) -> bool",
        ),
        "the parameters of `__exit__` should keep their types",
    )
}

/// Behaviour, against `CPython`: the `__exit__` of the class an instance is of
/// runs, and one that raised leaves the instance as it was.
#[test]
fn managers_of_a_hierarchy() -> TestResult {
    verified_program("managers_of_related_classes").map(drop)
}

/// Behaviour, against `CPython`: a manager may be of a protocol. A method that
/// returns nothing runs where the protocol says it may answer a `bool`.
#[test]
fn managers_of_a_protocol() -> TestResult {
    verified_program("managers_typed_as_protocols").map(drop)
}

/// Behaviour, against `CPython`: `as` stores in a name that is declared, an
/// attribute, an item or several names, inside the block; the manager may be
/// of a union or of an optional tested for `None`.
#[test]
fn targets_of_a_manager() -> TestResult {
    verified_program("manager_targets").map(drop)
}

/// Behaviour, against `CPython`: `__aenter__` and `__aexit__` are awaited.
#[test]
fn asynchronous_managers() -> TestResult {
    verified_program("async_managers").map(drop)
}

/// Behaviour, against `CPython`: `__context__` is the exception that was being
/// handled, in a handler, an `__exit__` and a `finally`.
#[test]
fn contexts_of_exceptions() -> TestResult {
    verified_program("exception_contexts").map(drop)
}

/// Behaviour, against `CPython`: a function the handler calls raises while the
/// exception is being handled too. A generator suspended in a handler takes the
/// exception with it.
#[test]
fn contexts_across_calls() -> TestResult {
    verified_program("exception_contexts_across_calls").map(drop)
}

/// Behaviour, against `CPython`: a coroutine awaited in a handler runs above
/// it, also after it was suspended.
#[test]
fn contexts_of_coroutines() -> TestResult {
    verified_program("exception_contexts_of_coroutines").map(drop)
}

/// A program that does not read `__context__` keeps no stack of the exceptions
/// being handled.
#[test]
fn no_contexts_where_none_is_read() -> TestResult {
    let program = verified_program("managers_that_see_the_exception")?;
    ensure(
        !program.contains("SMELT_PY_HANDLED") && !program.contains("SmeltPyExceptionContext"),
        "the exceptions being handled should not be kept",
    )
}

/// Behaviour, against `CPython`: a call that returns `None` runs where an
/// optional is wanted.
#[test]
fn calls_that_return_none_run() -> TestResult {
    verified_program("calls_that_answer_nothing").map(drop)
}

/// Behaviour, against `CPython`: an exception of the program's own class goes
/// where a builtin one is declared, and is still the object it was.
#[test]
fn exceptions_where_a_builtin_one_is_declared() -> TestResult {
    let program = verified_program("exceptions_in_declared_slots")?;
    ensure(
        program.contains("fn shown(e: Option<SmeltPyException>) -> String"),
        "a parameter declared `BaseException | None` should take the exception",
    )
}

/// Behaviour, against `CPython`: a call on a union binds its arguments to the
/// parameters of the class the receiver is of.
#[test]
fn a_union_of_signatures() -> TestResult {
    verified_program("calls_on_a_union_of_signatures").map(drop)
}

/// Behaviour, against `CPython`: a failed `assert` raises an `AssertionError`
/// with its message as argument, which a handler and an `__exit__` see. The
/// message is evaluated only then.
#[test]
fn a_failed_assert_is_an_exception() -> TestResult {
    verified_program("assertions_raise").map(drop)
}

/// Behaviour, against `CPython`: a union with `Exception` holds instances of the
/// program's exception classes, and each is still of its own class.
#[test]
fn exceptions_in_unions() -> TestResult {
    verified_program("exceptions_in_unions").map(drop)
}

/// Behaviour, against `CPython`: an exception held at a class of the program is
/// compared with one held at a builtin class by which object each is.
#[test]
fn exceptions_compared_across_types() -> TestResult {
    let program = verified_program("exceptions_compared")?;
    ensure(
        !program.contains("SmeltUnknown"),
        "two exceptions should be compared without an erased value",
    )
}

/// Behaviour, against `CPython`: a value of one of several exception classes is
/// itself where a builtin exception is declared, and in a `raise`.
#[test]
fn unions_of_exceptions_go_out_as_builtin_ones() -> TestResult {
    verified_program("unions_of_exceptions").map(drop)
}
