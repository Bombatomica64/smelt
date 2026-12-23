//! Text built by appending.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `s += piece` on an attribute, a `nonlocal` and
/// a `global`, where the piece reads or changes `s` and where someone kept the
/// old text.
///
/// Rule: the append writes the buffer in place (`push_str`).
#[test]
fn a_text_append_writes_in_place_and_changes_no_earlier_copy() -> TestResult {
    let program = verified_program("text_appends_in_place")?;
    ensure(
        program.contains(".text.push_str("),
        format!("a field append does not write in place:\n{program}"),
    )
}
