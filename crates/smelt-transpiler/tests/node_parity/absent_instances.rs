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
    ensure(
        !program.contains("SmeltUnknown::Object(smelt_value)"),
        format!("an `instanceof` asks an erased value:\n{program}"),
    )
}
