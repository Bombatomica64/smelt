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

/// Rule: a signal keeps its listener, so a function parameter that one calls is owned;
/// and a method the program puts in the place of the platform's is the one called.
#[test]
fn signal_methods_replaced() -> TestResult {
    verified_program("signal_methods_replaced", &[]).map(drop)
}

/// Rule (#716): a `DOMException` the runtime makes says its name, code and message in a
/// program that names no `DOMException` of its own.
#[test]
fn exception_made_by_runtime() -> TestResult {
    verified_program("exception_made_by_runtime", &[]).map(drop)
}

/// Rule (#716): `DOMException` read as a value makes one where it is called, from a
/// message and a name or the options in its place.
#[test]
fn exception_by_value() -> TestResult {
    verified_program("exception_by_value", &[]).map(drop)
}
