//! Literals asserted `as const`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: an object, one inside another and a list of them are records, read
/// by field, kept by a generic callee and grouped; what has keys or positions of several types
/// prints as before.
#[test]
fn a_literal_as_const_is_a_record() -> TestResult {
    let program = verified_program("records_as_const", &[])?;
    ensure(
        !program.contains("limits: SmeltRecord<") && !program.contains("step: SmeltRecord<"),
        format!("a literal under `as const` is a dictionary:\n{program}"),
    )
}
