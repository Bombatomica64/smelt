//! Text built by appending, and text made from codes.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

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

/// Behaviour, against Node: a piece whose own `toString` shortens or grows the
/// list it is read from, appended to a module variable while the list is walked
/// by index, by item, inside a template and by `join`.
///
/// Rule: the list is not borrowed while the append converts the piece
/// (`rvalue_converted_operands` in `list_borrow.rs`).
#[test]
fn an_appended_piece_may_change_the_list_it_is_read_from() -> TestResult {
    verify_node_parity("text_append_changes_the_list")
}

/// Behaviour, against Node: numbers as text around 2^53 and 1e21, and JSON, UTF-8 and
/// UTF-16 of text whose runs of plain characters end at each awkward one: an escape, a
/// control, U+2028, a lone surrogate, a pair.
#[test]
fn text_by_runs() -> TestResult {
    verified_program("text_by_runs", &[]).map(drop)
}
