//! Python's `re`: patterns, matches, and what a program does with them.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: searches, spans, `sub`, `split` and `findall`.
///
/// Type preservation: a group that takes part in every match is a `str`, and so is
/// each part of a split by a pattern whose groups all do.
#[test]
fn library_regex_matches() -> TestResult {
    let program = verified_program("library_regex_matches")?;
    ensure(
        program.contains("SmeltPyMatch::taken("),
        "a group that is in every match lost its type",
    )?;
    ensure(
        program.contains("SmeltPyPattern::split_plain("),
        "a split by a written pattern lost its type",
    )
}

/// Behaviour, against `CPython`: groups that took no part, matches held and passed
/// on, functions given to `sub`, and the errors of patterns and matches.
#[test]
fn library_regex_values() -> TestResult {
    verified_program("library_regex_values").map(drop)
}

/// Behaviour, against `CPython`: classes over all of Unicode, anchors, flags,
/// look-around, conditions and empty matches.
#[test]
fn library_regex_syntax() -> TestResult {
    verified_program("library_regex_syntax").map(drop)
}

/// Behaviour, against `CPython`: a reference to a group in capital or small letters,
/// told by a flag, for the whole pattern or for a part of it.
#[test]
fn library_regex_repeats_in_either_case() -> TestResult {
    verified_program("library_regex_repeats_in_either_case").map(drop)
}

/// Behaviour, against `CPython`: characters named in a pattern, in a set and when the
/// program runs, and names Unicode does not have.
///
/// Cost: a program holds the names its own texts have, and one without any has no table.
#[test]
fn library_regex_named_characters() -> TestResult {
    let program = verified_program("library_regex_named_characters")?;
    ensure(
        program.contains("(\"EM DASH\", Some("),
        "a named character is not in the program",
    )?;
    ensure(
        !program.contains("(\"SNOWMAN\", "),
        "a text no pattern takes a name from is in the table",
    )?;
    let plain = verified_program("library_regex_scanner")?;
    ensure(
        !plain.contains("smelt_py_named_character"),
        "a program that names no character holds the table",
    )
}

/// Behaviour, against `CPython`: a name joined to an open `\N{`, by `+` and in an
/// f-string, when it stands in no closed one.
#[test]
fn library_regex_names_put_together() -> TestResult {
    verified_program("library_regex_names_put_together").map(drop)
}

/// Behaviour, against `CPython`: a scanner asks one long text for a match from many
/// places, in characters, and a text that changed is not the one searched before.
#[test]
fn library_regex_scanner() -> TestResult {
    verified_program("library_regex_scanner").map(drop)
}

/// Behaviour, against `CPython`: 1,500 patterns put together at random, each on eight
/// texts of which some are not ASCII, by every way to search.
#[test]
fn library_regex_random() -> TestResult {
    verified_program("library_regex_random").map(drop)
}
