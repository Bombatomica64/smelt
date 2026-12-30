//! Values read for the last time.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The last read of a value hands it over: the emitted Rust neither copies it
/// nor changes what the program sees through another handle, in a statement
/// that reads it twice, or after it is freed. A template that repeats a value
/// it was handed is a use-after-move compile error.
///
/// Layout, on the same source: `optional`, `nullish` and `union` erase their
/// value without a copy.
#[test]
fn given_up_values() -> TestResult {
    let program = verified_program("given_up_values", &[])?;
    for name in ["optional", "nullish", "union"] {
        let body = program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}"))
            .map_or("", |(body, _)| body);
        ensure(
            !body.is_empty() && !body.contains(".clone()"),
            format!("`{name}` copies the value it gives up:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a value whose conversion is written once for each
/// of its parts is made once and handed on once: tuples and unions of them
/// through `any`, from a variable, a call, a container, a promise and a function.
#[test]
fn values_converted_by_parts() -> TestResult {
    verified_program("values_converted_by_parts", &[]).map(drop)
}

/// A field or a tuple item leaves its variable at its last read, although the
/// variable is read again. It stays where the next turn or a handler reads
/// it, and in an object other names reach, one with a destructor included. A list's
/// item is looked at where it is, and only the parts that are taken are copied.
///
/// Layout, on the same source: each function with what it takes out and leaves.
#[test]
fn given_up_parts() -> TestResult {
    let program = verified_program("given_up_parts", &[])?;
    let layout = [
        ("turns", "name = (*__smelt_for_item).0.clone();"),
        ("dealt", "words = &one.words;"),
        ("until", "kept = pair.0;"),
        ("same_each_turn", "first = pair.0.clone();"),
        ("dealt_again", "title = one.title.clone();"),
        ("handled", "first = pair.0.clone();"),
        ("captured", "first = pair.0;"),
        ("captured_card", "title = one.title.clone();"),
        ("knotted", "parts = knot.0.borrow().parts.clone();"),
    ];
    for (name, expected) in layout {
        let body = program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .map_or("", |(body, _)| body);
        ensure(
            body.contains(expected),
            format!("`{name}` does not read as `{expected}`:\n{body}"),
        )?;
    }
    Ok(())
}

/// A closure has what it captures: it takes a variable the body is done with, copies
/// one the body or another closure still reads, and shares a cell with it for one that
/// changes. A closure that a list operation or a replacer calls is written there, or
/// named where a variable it captured is gone by then.
///
/// Layout, on the same source: the function `keeps` returns takes all four variables.
#[test]
fn closure_captures() -> TestResult {
    let program = verified_program("closure_captures", &[])?;
    let keeps = program
        .split_once("fn keeps(name")
        .and_then(|(_, rest)| rest.split_once("\n}\n"))
        .map_or("", |(body, _)| body);
    let copies = ["prefix", "box_", "count"].map(|name| format!("let {name} = {name}"));
    ensure(
        keeps.contains("move ||") && !copies.iter().any(|copy| keeps.contains(copy.as_str())),
        format!("the closure is the last reader of its variables:\n{keeps}"),
    )
}
