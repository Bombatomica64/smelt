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

/// Behaviour, against `CPython`: an exception raised inside `__str__`,
/// `__repr__` or an awaited coroutine reaches the `except` of its own class
/// with its fields, past one naming another class.
#[test]
fn an_exception_keeps_its_class_until_it_is_caught() -> TestResult {
    verify_python_parity("caught_classes")
}

/// Behaviour, against `CPython`: an exception whose class JavaScript has too
/// (`TypeError`, `SyntaxError`) is a Python one wherever its type says so: in a
/// parameter, a field, a list, a dictionary and an `except`; so is a class of the
/// program with such a name (`EvalError`).
#[test]
fn exceptions_named_as_in_javascript() -> TestResult {
    verified_program("exceptions_named_as_in_javascript")?;
    Ok(())
}

/// Behaviour, against `CPython`: a caught exception, a parameter, a list item
/// and an `Any` asked whether they are of an exception class below their static
/// type, of the program and builtin, alone and in a tuple, with `isinstance`
/// and in a `match`; what the test proves of the value in the branch.
#[test]
fn isinstance_of_exceptions() -> TestResult {
    verify_python_parity("isinstance_of_exceptions")
}

/// Behaviour, against `CPython`: `isinstance` with a class below the one an
/// optional holds proves a value of that class, of the program's own classes
/// and of its exceptions.
#[test]
fn optional_values_of_a_class_below() -> TestResult {
    verify_python_parity("optional_values_of_a_class_below")
}

/// Behaviour, against `CPython`: an instance of an exception class of the
/// program passed, returned, stored and listed where an `Exception` goes keeps
/// its class.
#[test]
fn exceptions_at_a_base() -> TestResult {
    verify_python_parity("exceptions_at_a_base")
}

/// Behaviour, against `CPython`: a value held at a base, in an optional and in
/// a union asked whether it is of a class below, and read as that class.
#[test]
fn isinstance_below_the_static_type() -> TestResult {
    verify_python_parity("isinstance_below_the_static_type")
}

/// Behaviour, against `CPython`: a class within a class, alone and in a tuple,
/// asked of an `object`.
#[test]
fn isinstance_of_nested_classes() -> TestResult {
    verify_python_parity("isinstance_of_nested_classes")
}
