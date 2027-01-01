//! `AbortController` and `AbortSignal` as types of their own.

use crate::common::TestResult;
use crate::verified_program;

/// Rule: a value typed `AbortController` or `AbortSignal` is a handle on the one
/// object it is wherever its type is not known.
///
/// Behaviour, against Node: identity, `instanceof`, `aborted`, `reason`, listeners in
/// their order and once each, `onabort`, the three statics, and a signal in options,
/// fields, lists, maps and untyped places. Before, each was an untyped value.
#[test]
fn abort_signals() -> TestResult {
    verified_program("abort_signals", &[]).map(drop)
}

/// Behaviour, against Node: `console.log` of both, `in`, destructuring, a union with
/// a text, and `controller.abort` bound as a value.
#[test]
fn abort_signals_printed() -> TestResult {
    verified_program("abort_signals_printed", &[]).map(drop)
}

/// Behaviour, against Node: a reason thrown in an `async` function, an object asserted
/// to be a signal, a class with a method `abort`, generic and untyped code, listeners
/// added or replaced while they run, and the signal of a `Request`.
#[test]
fn abort_edges() -> TestResult {
    verified_program("abort_edges", &[]).map(drop)
}
