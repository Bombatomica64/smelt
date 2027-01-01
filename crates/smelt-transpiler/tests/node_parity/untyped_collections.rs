//! Collections, requests and responses held by a value of type `any`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `forEach`, `keys`, `values`, `entries`, a spread and a loop
/// over an untyped `Headers`, `URLSearchParams` or `FormData`, live while it changes; a
/// `Headers` made of any init; the combinators of `Promise` over an untyped list.
#[test]
fn untyped_collections() -> TestResult {
    verified_program("untyped_collections", &[]).map(drop)
}

/// Behaviour, against Node: a `Request` and a `Response` made of an untyped body and
/// init, a body handed on, and `text()`, `json()` and `bodyUsed` of an untyped one.
///
/// Type preservation, on the same source: what is made of them is typed.
#[test]
fn untyped_requests() -> TestResult {
    let program = verified_program("untyped_requests", &[])?;
    ensure(
        program.contains("fn again(body: SmeltUnknown, init: SmeltUnknown) -> SmeltResponse"),
        "a response made of untyped parts is not a typed one",
    )
}

/// Rule: a list, map, set or record read as `any` through an interface is the one the
/// object holds.
///
/// Behaviour, against Node: writes on either side are seen on the other, and two reads
/// give the same object.
#[test]
fn viewed_containers() -> TestResult {
    verified_program("viewed_containers", &[]).map(drop)
}
