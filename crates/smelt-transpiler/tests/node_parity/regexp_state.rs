//! The state of a `RegExp`, and what `replace` and `replaceAll` do with it.

use crate::common::TestResult;
use crate::verify_node_parity;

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
