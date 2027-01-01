//! A type that maps another one's properties or positions, where the checker knows them all.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `{ -readonly [K in keyof T]: T[K] }`, `DeepPartial`, `Pick`, `Omit`
/// and `Record` with literal keys are records: no field is read from an untyped value.
#[test]
fn a_mapped_record_keeps_its_fields() -> TestResult {
    let program = verified_program("mapped_records", &[])?;
    let own = program.split_once("@smelt:prelude-end").map(|(_, own)| own);
    let untyped: Vec<&str> = own
        .unwrap_or(&program)
        .lines()
        .filter(|line| line.contains("smelt_get_unknown_field(&"))
        .filter(|line| !line.contains("fn "))
        .collect();
    ensure(
        untyped.is_empty() && program.contains("head: PickUser"),
        format!("fields of mapped records are untyped: {untyped:#?}\n{program}"),
    )
}

/// Behaviour, against Node: a call answers the record or the tuple its type maps what it was
/// given to, which is the object the callee keeps. What a body asserts at such a type nothing
/// checked, so a position may hold less than the type says: `rows` stays untyped.
#[test]
fn a_call_answers_the_object_its_callee_keeps() -> TestResult {
    verified_program("mapped_call_results", &[]).map(drop)
}
