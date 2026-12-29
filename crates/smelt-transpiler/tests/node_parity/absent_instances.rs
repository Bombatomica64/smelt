//! `instanceof` on a value that may be absent.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `null` and `undefined` are instances of nothing, a
/// value that is there answers as it does alone, and a type with both absences
/// answers as one with either.
///
/// Type preservation: a union is asked for its arm and a class for its own
/// identity; neither is erased to be asked.
#[test]
fn an_absent_value_is_an_instance_of_nothing() -> TestResult {
    let program = verified_program("absent_instances", &[])?;
    for test in [
        "value.as_ref().is_some_and(|smelt_inner| match smelt_inner { Some(SmeltUnion",
        "value.as_ref().is_some_and(|smelt_inner| smelt_inner.is_some())",
        "value.as_ref().is_some_and(|smelt_inner| smelt_inner.as_ref().is_some_and(|smelt_value| !smelt_value.is_weak()))",
    ] {
        ensure(
            program.contains(test),
            format!("no `instanceof` is written `{test}`:\n{program}"),
        )?;
    }
    let erased = ["&value", "value", "value.clone()", "&value.clone()"]
        .iter()
        .any(|read| program.contains(&format!("matches!({read}, Some(SmeltUnknown::")));
    ensure(
        !erased,
        format!("an `instanceof` asks an erased value:\n{program}"),
    )
}
