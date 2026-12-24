//! Text built by appending, and text made from codes.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `s += piece` on a field, a captured variable, a
/// module variable and a static, where the piece reads or changes `s`, where
/// someone kept the old text, where a setter runs, and where the piece throws.
///
/// Rule: the append writes the buffer in place (`push_str`), and a field with a
/// setter is still written through the setter.
#[test]
fn a_text_append_writes_in_place_and_changes_no_earlier_copy() -> TestResult {
    let program = verified_program("text_appends_in_place", &[])?;
    for expected in [
        ".text.push_str(",
        "smelt_capture_all.borrow_mut().push_str(",
        ".with_borrow_mut(|smelt_text| smelt_text.push_str(",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `String.fromCharCode` and `String.fromCodePoint`
/// with no, one and many arguments, with spreads beside them, codes that wrap
/// and truncate, and a surrogate pair made by two appends.
///
/// Rule: codes written as arguments need no list, and a text made of code units
/// only to be appended is never allocated.
#[test]
fn text_from_codes_needs_no_list() -> TestResult {
    let program = verified_program("text_from_codes", &[])?;
    for expected in [
        "JsString::from_units(&[(closure_arg_0 % 65536.0) as i64 as u16])",
        "+ JsStr::from_units(&",
        ".text.push_str(JsStr::from_units(&",
        "borrow_mut().push_str(JsStr::from_units(&",
        "smelt_text.push_str(JsStr::from_units(&",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}
