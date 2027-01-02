//! Literals with many constant entries.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a list, a `Set`, a `Map` and a dictionary of more than 16
/// constants, built twice by the same function with a write in between, a key listed twice,
/// a lone surrogate, negative numbers and `-0`, and names of a dictionary that are whole numbers among them.
///
/// Shape, on the same source: each such literal is one array and a loop over it, and the
/// one with a computed entry is written entry by entry.
#[test]
fn large_literals() -> TestResult {
    let program = verified_program("large_literals", &[])?;
    let arrays = program.matches("static SMELT_ENTRIES: [").count();
    ensure(
        arrays == 12,
        format!("{arrays} literals are an array, and not 12"),
    )?;
    ensure(
        program.contains("SmeltLiteral::Units(&[0xD83D])"),
        "the lone surrogate is not in an array",
    )
}
