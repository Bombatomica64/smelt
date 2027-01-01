//! Tuples as set members and dict keys.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Python hashes and compares a tuple by value, wherever it is a set member or
/// a dict key: nested, holding text, `None`, a `float`, a NaN or mixed numbers
/// (`1 == 1.0 == True`). A set of tuples of hashable scalars holds those tuples,
/// never an erased value.
#[test]
fn tuple_set_members() -> TestResult {
    let sources = verified_program("tuple_set_members")?;
    for (container, held) in [
        (
            "SmeltPrimSet<(SmeltPyInt, SmeltPyInt)>",
            "set[tuple[int, int]]",
        ),
        ("SmeltPrimSet<(String, String)>", "set[tuple[str, str]]"),
        (
            "SmeltPrimSet<((SmeltPyInt, String), bool)>",
            "a set of nested tuples",
        ),
        ("SmeltJsSet<(f64, f64)>", "set[tuple[float, float]]"),
    ] {
        ensure(
            sources.contains(container),
            format!("{held} should be a `{container}`"),
        )?;
    }
    Ok(())
}

/// The same when the tuple, or the whole set, is an `Any`: a typed set finds
/// the member it would find for the typed tuple, and nothing for a value no
/// member can equal.
#[test]
fn any_tuple_keys() -> TestResult {
    verified_program("any_tuple_keys")?;
    Ok(())
}

/// Behaviour, against `CPython`: the empty tuple is a tuple of no items, in a
/// union with `None`, in another container, held as `object` and as JSON.
#[test]
fn empty_tuples() -> TestResult {
    let sources = verified_program("empty_tuples")?;
    ensure(
        sources.contains("fn nothing() -> [(); 0]"),
        "`tuple[()]` should not be the type of `None`",
    )
}

/// A named tuple with a subclass that overrides a method is a shared object, and compares
/// with a plain tuple by its items, wherever the object keeps them.
#[test]
fn shared_named_tuples() -> TestResult {
    let sources = verified_program("shared_named_tuples")?;
    ensure(
        sources.contains("level: ::std::cell::Cell<f64>"),
        "`Reading` should keep its number in a `Cell`",
    )
}

/// Behaviour, against `CPython`: tuples of seven to twelve items printed, held in an
/// `Any`, written as JSON and used as keys, which was Rust that did not compile.
#[test]
fn long_tuples() -> TestResult {
    verified_program("long_tuples").map(drop)
}
