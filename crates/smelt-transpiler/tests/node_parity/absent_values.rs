//! `null` and `undefined` where a value crosses between types.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a `number | null` given to a `T | undefined`, a
/// `number | undefined` given to a `T | null`, a type with both, and the same
/// for results, keep the absent value they hold. A `null` used to arrive as
/// `undefined`, and an `undefined` result as `NaN`.
///
/// Type preservation, on the same source: the caller's values keep their
/// types; `lastOf`'s result is stored with a layer for each absent value.
#[test]
fn absence_across_generic_calls() -> TestResult {
    let program = verified_program("absence_across_generic_calls", &[])?;
    ensure(
        program.contains(": Option<Option<f64>> = match last_of("),
        format!("the result is stored at its own type:\n{program}"),
    )
}

/// Behaviour, against Node: `Number`, `String`, `Boolean`, a template and `+`
/// on a value that may be `null`, `undefined` or both. `Number(null)` is `0`
/// and `Number(undefined)` is `NaN`; a value admitting both used to convert to
/// `0` even when it was present.
#[test]
fn absent_primitive_conversions() -> TestResult {
    verified_program("absent_primitive_conversions", &[]).map(|_| ())
}

/// Behaviour, against Node: `a ?? b` where `b` may be absent too. The result is
/// `null` or `undefined` as `b` is, a chain goes on to its next fallback, and a
/// fallback is evaluated only when it is needed. A `T | null | undefined`
/// fallback used to lose its `null`, and `a ?? b ?? c` threw, even with `a`
/// present.
#[test]
fn absent_fallbacks() -> TestResult {
    verified_program("absent_fallbacks", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_all() -> TestResult {
    verified_program("coalesce_forms_all", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_record() -> TestResult {
    verified_program("coalesce_forms_record", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_string() -> TestResult {
    verified_program("coalesce_forms_string", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_number() -> TestResult {
    verified_program("coalesce_forms_number", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_bool() -> TestResult {
    verified_program("coalesce_forms_bool", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_list() -> TestResult {
    verified_program("coalesce_forms_list", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_union() -> TestResult {
    verified_program("coalesce_forms_union", &[]).map(|_| ())
}

/// Scratch: the forms of `??`.
#[test]
fn coalesce_forms_class() -> TestResult {
    verified_program("coalesce_forms_class", &[]).map(|_| ())
}
