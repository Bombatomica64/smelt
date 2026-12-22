//! Values the source asserts to be present (`x!`, `x as T`) and that are not.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: an absent value behind an assertion throws a
/// `TypeError` where it is used as an object, naming `null` or `undefined` and
/// the member: fields, methods, calls, indexes, spreads, iteration, nested
/// assertions, and a local, a parameter or a pattern the assertion is bound to.
#[test]
fn asserted_absent_member() -> TestResult {
    verified_program("asserted_absent_member", &[]).map(drop)
}

/// Behaviour, against Node: an assertion throws nothing by itself. Tests of the
/// asserted value (`if`, `&&`, `??`, `===`, `typeof`) see the absence, and a use
/// as an object throws, through fields, lists, maps, generics and `async` code.
///
/// Type preservation, on the same source: where a test already proved the value
/// present, the assertion adds no check.
#[test]
fn asserted_absent_uses() -> TestResult {
    let program = verified_program("asserted_absent_uses", &[])?;
    let proven = program
        .split_once("fn proven(")
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map_or("", |(body, _)| body);
    ensure(
        proven.contains("name") && !proven.contains("smelt_throw_absent"),
        format!("a proven value is checked again:\n{proven}"),
    )
}

/// Behaviour, against Node: `x!.a = f()` and `x![k()] = f()` run `k` and `f`
/// before they find `x` absent, write to the object `x` was before `f` replaced
/// it, and do not undo that replacement.
#[test]
fn asserted_absent_write() -> TestResult {
    verified_program("asserted_absent_write", &[]).map(drop)
}
