//! `isinstance` and `type(x).__name__` of a value whose type is a type parameter.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_python_parity};

/// Behaviour, against `CPython`: every builtin class, a class, its subclass
/// held through a slot of the base, an enum and a union's member, asked of a
/// type parameter; the value then read as what the test found (operators,
/// arguments, methods, a change to the instance itself) in the branch, after
/// `continue` and `assert`, in a loop's test, a comprehension, a lambda and a
/// nested function; a name stored again after its test; and `type(e).__name__` where an `except` names several
/// classes.
///
/// Type preservation: the type argument answers the test, so the functions stay
/// generic and nothing of theirs reaches the erased runtime.
///
/// Planted defects (2026-12-22, each restored after): a test's fact kept after a
/// store; a subclass held by value in a slot of its base; a closure that
/// forgets what its function proved.
#[test]
fn isinstance_of_a_type_parameter() -> TestResult {
    let program = verified_program("isinstance_type_parameter")?;
    for name in [
        "kind",
        "increment",
        "forwarded",
        "grow",
        "area",
        "total",
        "lengths",
        "picked",
        "boxed",
        "asked",
        "only_nested",
    ] {
        let (_, generic) = program
            .split_once(&format!("pub(crate) fn {name}<"))
            .ok_or_else(|| format!("`{name}` is no longer generic"))?;
        let body = generic
            .split_once("{\n")
            .and_then(|(_, rest)| rest.split("\n}\n").next())
            .ok_or_else(|| format!("`{name}` has no body"))?;
        ensure(
            !body.contains("nknown") && !body.contains("SmeltPyValue"),
            format!("a type parameter was erased to test it:\n{body}"),
        )?;
    }
    let calls = generated_fn(&program, "reads")?;
    ensure(
        calls.contains("increment(SmeltPyInt::Small(3)"),
        format!("a call no longer passes its own type:\n{calls}"),
    )
}

/// Behaviour, against `CPython`: an optional `T` that a test found to be an
/// instance, passed where a `T` is wanted: appended, inserted, stored by key,
/// passed on and returned; tested against one class, several, a container and
/// a class of the program; after `continue`, in a lambda, and in a loop that
/// stores the name again.
///
/// Type preservation: the functions stay generic.
#[test]
fn a_tested_optional_is_present() -> TestResult {
    let program = verified_program("isinstance_proves_present")?;
    for name in [
        "keep",
        "keep_several",
        "keep_list",
        "keep_named",
        "store",
        "named",
        "forward",
        "kept",
        "later",
        "again",
    ] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}<")),
            format!("`{name}` is no longer generic"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: an exception raised inside `__str__` or
/// `__repr__` reaches the `except` of its own class with its fields, past one
/// naming another class, also out of an awaited coroutine.
#[test]
fn an_exception_raised_in_str_keeps_its_class() -> TestResult {
    verify_python_parity("raise_in_str")
}
