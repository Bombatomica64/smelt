//! Erased objects that contain themselves, read at a record type.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: an erased object that contains itself is one typed
/// record, through lists, maps, sets, optionals, unions, tuples, type arguments
/// and other records. Its conversion had no end and overflowed the stack.
///
/// Type preservation, on the same source: the record is typed, its field too.
/// A literal asserted to be a record is that record from the start (`chain`).
#[test]
fn erased_cycles() -> TestResult {
    let program = verified_program("erased_cycles", &[])?;
    for expected in [
        "next: Option<Maybe>",
        "SmeltOpenRecord::<Maybe>::open",
        "let mut a: Chain = Chain(",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}
