//! `async` functions: what they await and what their promise settles with.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: `await p`, and `return p` from an `async` function,
/// of a promise that may be absent wait for the promise where there is one and
/// answer its own absence (`null`, `undefined`) otherwise. Both ways suspend
/// for a job turn, and a rejection reaches the enclosing `catch`.
///
/// Type preservation, on the same source: the settled value keeps its type, and
/// an unannotated `async` callback's list is a list of promises, never erased.
#[test]
fn await_optional_promise() -> TestResult {
    let program = verified_program("await_optional_promise", &[])?;
    ensure(
        program.contains("SmeltList<SmeltFuture<Option<f64>>>")
            && !program
                .lines()
                .any(|line| line.contains("let _smelt_tmp") && line.contains("from_erased(")),
        format!("the callback's promises keep their settled type:\n{program}"),
    )?;
    ensure(
        program.contains("let mut v: Option<Option<f64>>"),
        format!("both absences keep a layer of their own:\n{program}"),
    )
}

/// Behaviour, against Node: an `async` body that returns a promise on some ways
/// and a plain value on others settles with either, in a declaration, an arrow,
/// a function expression, and a class or object method, annotated or not. The
/// promise settles after `finally`, and its rejection leaves the function: the
/// `catch` around `return p` does not see it.
///
/// Type preservation, on the same source: an unannotated body answers
/// `number | null`, never a promise inside a promise.
#[test]
fn async_returned_promises() -> TestResult {
    let program = verified_program("async_returned_promises", &[])?;
    let declared = program
        .lines()
        .find(|line| line.contains("async fn declared"));
    ensure(
        declared.is_some_and(|line| line.contains("Result<Option<f64>,")),
        format!("the inferred return is the settled type: {declared:?}"),
    )
}

/// Behaviour, against Node: the exit decides what is awaited, wherever it is. A
/// `return p` inside a loop or a branch, in a `void` body, or past a `finally`
/// settles its promise there, and the plain exits beside it await nothing.
///
/// Type preservation, on the same source: a settled promise is returned
/// straight from its exit, with no erased value on the way.
#[test]
fn async_returned_promise_exits() -> TestResult {
    let program = verified_program("async_returned_promise_exits", &[])?;
    ensure(
        !program
            .lines()
            .any(|line| line.contains("let _smelt_tmp") && line.contains("SmeltUnknown")),
        format!("the exits keep their types:\n{program}"),
    )
}

/// Behaviour, against Node: `await null` and `await undefined` resume a turn
/// later with the value awaited, in a `try` and outside one.
///
/// Type preservation, on the same source: an awaited `null` is a `JsNull`.
#[test]
fn awaited_absences() -> TestResult {
    let program = verified_program("awaited_absences", &[])?;
    ensure(
        program.contains(": JsNull = "),
        format!("an awaited `null` keeps its type:\n{program}"),
    )
}

/// Behaviour, against Node: `for await` over an async generator, a class with an
/// async iterator, and lists and sets of promises; leaving the loop early closes
/// the generator, and a rejected item reaches the `catch` around the loop.
#[test]
fn async_iteration() -> TestResult {
    verified_program("async_iteration", &[]).map(drop)
}

/// Requests made of an async generator while it runs (`it.next(); it.next()`)
/// ran it at once and panicked; a `for await` read its values before code that
/// comes first; `return` before the first `next` ran the body.
#[test]
fn async_generator_requests() -> TestResult {
    verified_program("async_generator_requests", &[]).map(drop)
}

/// Behaviour, against Node: `c ? value : promise`, `c && promise` and
/// `promise ?? value` settle with either arm, returned or awaited. Such a
/// function did not compile.
///
/// Type preservation, on the same source: the settled arms keep their type.
#[test]
fn promise_arms() -> TestResult {
    let program = verified_program("promise_arms", &[])?;
    let nested = generated_fn(&program, "nested")?;
    ensure(
        nested.contains("Result<f64,") && !nested.contains("SmeltUnknown"),
        format!("the arms keep their type:\n{nested}"),
    )
}

/// Behaviour, against Node: an imported module may start a promise at its top
/// level without waiting for it. It was refused as a module that awaits.
#[test]
fn start_up_promises() -> TestResult {
    verified_program("start_up_promises", &["other.ts"]).map(drop)
}

/// Behaviour, against Node: the elements of `Array.from({ length }, f)` are
/// what `f` answers, a promise among them, so every `Promise` combinator takes
/// the array; `race` and `any` over an array answer one entry's value.
///
/// Type preservation, on the same source: the promises keep their settled type.
#[test]
fn array_from_callback_results() -> TestResult {
    let program = verified_program("array_from_callback_results", &[])?;
    ensure(
        program.contains("SmeltList<SmeltFuture<f64>>")
            && program.contains("SmeltList<SmeltFuture<JsString>>"),
        format!("the callback's promises keep their settled type:\n{program}"),
    )
}

/// Rule: a handler of `then`, `catch` or `finally` that is no function is ignored:
/// the value or the rejection passes through it.
///
/// Behaviour, against Node: `undefined`, `null` and other values in every place, as
/// untyped values, typed optional handlers, fields and elements of a list; callable
/// objects; a handler that throws or answers a promise; and an untyped promise.
#[test]
fn handlers_that_are_no_function() -> TestResult {
    verified_program("handlers_that_are_no_function", &[]).map(drop)
}
