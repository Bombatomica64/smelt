//! The state of a `RegExp`, and what `replace` and `replaceAll` do with it.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity};

/// `$&`, `$$` and the other patterns were left as written when the pattern of
/// the call was a text.
#[test]
fn a_text_pattern_expands_its_replacement() -> TestResult {
    verify_node_parity("replacement_patterns")
}

/// `lastIndex` was not read by a sticky `replace`, `match`, `search` or
/// `matchAll`, nor written by any of them.
#[test]
fn the_methods_of_a_text_keep_last_index() -> TestResult {
    verify_node_parity("regexp_last_index")
}

/// A pattern without the `g` flag was replaced once, or everywhere.
#[test]
fn a_pattern_without_the_global_flag_throws() -> TestResult {
    verify_node_parity("global_patterns")
}

/// An erased `RegExp` was a copy of the state it had when it was erased.
#[test]
fn an_erased_regexp_is_the_same_object() -> TestResult {
    verify_node_parity("erased_regexp_state")
}

/// A replacer function was refused with a text pattern, as was a regex built in
/// the call with its flags.
#[test]
fn a_replacer_function_takes_every_pattern() -> TestResult {
    verify_node_parity("replacer_functions")
}

/// The module's constant was used in place of a parameter of the same name.
#[test]
fn a_pattern_is_the_innermost_binding_of_its_name() -> TestResult {
    verify_node_parity("shadowed_patterns")
}

/// Behaviour, against Node: each evaluation of a regex literal is a new object
/// with its own identity and `lastIndex`, in loops and in functions called more
/// than once, also when an earlier one was left in the middle of a text.
///
/// On the same source: the pattern is compiled once and its text is not built
/// again.
#[test]
fn a_regex_literal_is_compiled_once() -> TestResult {
    let program = verified_program("regex_literals", &[])?;
    let first = generated_fn(&program, "first")?;
    ensure(
        first.contains(r#"smelt_regex!("\\d+", "g")"#),
        format!("the literal must share its compiled pattern:\n{first}"),
    )
}

/// Behaviour, against Node: a pattern or flags the language refuses throw a
/// `SyntaxError` at the construction. Written out as `new RegExp("[")` they did
/// not, and an unused one was never reported.
#[test]
fn an_invalid_pattern_throws_at_its_construction() -> TestResult {
    verify_node_parity("regex_construct")
}
