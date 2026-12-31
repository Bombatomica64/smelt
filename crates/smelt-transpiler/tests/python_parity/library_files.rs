//! `pathlib`, `open`, the files it answers and `bytes`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: the normal form of a path (`a/./b/` is `a/b`,
/// `//x` keeps two slashes, `..` stays), its parts, joins, order and hash, and
/// the `ValueError`s of a name, a suffix or a base that does not fit.
#[test]
fn library_paths() -> TestResult {
    let program = verified_program("library_paths")?;
    ensure(
        program.contains("SmeltPyPath::new("),
        "a path is not made by the runtime's own type",
    )
}

/// Behaviour, against `CPython`: paths in fields, unions, defaults, callbacks and
/// containers, a spread list of parts, and the order a call's keywords run in.
///
/// Type preservation: a dictionary keyed by paths says so, and a path in a
/// union is an arm of its own.
#[test]
fn library_path_values() -> TestResult {
    let program = verified_program("library_path_values")?;
    ensure(
        program.contains("<SmeltPyPath, SmeltList<String>>"),
        "a dictionary keyed by paths lost its type",
    )
}

/// Behaviour, against `CPython`: writing, reading and walking a folder, and what
/// the exceptions of a missing file, a folder and a closed file say.
///
/// A module that opens a file as it is imported is ordinary code: the run that
/// looks for definitions made at import has no such file and must not decide.
#[test]
fn library_text_files() -> TestResult {
    verified_program("library_text_files").map(drop)
}

/// Behaviour, against `CPython`: binary files, `bytes` and its text, encodings,
/// new lines, `print(file=...)`, and the attributes of an `OSError`.
#[test]
fn library_file_modes() -> TestResult {
    let program = verified_program("library_file_modes")?;
    ensure(
        program.contains(r#"SmeltPyBytes::new(b"ab\x00\xff\n\'q\'")"#),
        "a `bytes` literal is not written as one",
    )
}

/// Behaviour, against `CPython`: files in fields, parameters and lists, decoding
/// errors, a file of many buffers, and one left open, written when the program
/// ends.
#[test]
fn library_files_held() -> TestResult {
    verified_program("library_files_held").map(drop)
}

/// Behaviour, against `CPython`: a file made for one call is written and closed once
/// the call is done, unless the call keeps it.
#[test]
fn library_files_let_go() -> TestResult {
    verified_program("library_files_let_go").map(drop)
}

/// Behaviour, against `CPython`: patterns, links, moves, and the class, number and
/// text of the exception each failure raises.
#[test]
fn library_directories() -> TestResult {
    verified_program("library_directories").map(drop)
}

/// Behaviour, against `CPython`: library values in slots that say nothing of
/// their type, told apart by `isinstance`, compared, ordered and hashed.
#[test]
fn library_values_without_a_type() -> TestResult {
    verified_program("library_values_without_a_type").map(drop)
}

/// Behaviour, against `CPython`: an `OSError` the program makes, itself or by a
/// class of its own, tells the number, the text and the files among its arguments
/// and is of the class its number has.
#[test]
fn os_errors_of_the_program() -> TestResult {
    verified_program("os_errors_of_the_program").map(drop)
}

/// Behaviour, against `CPython`: one program that exits with a status and raises
/// for its files, whose command line and commands take paths, and whose
/// conditions name their value.
#[test]
fn exits_and_failed_files() -> TestResult {
    verified_program("exits_and_failed_files").map(drop)
}

/// Decode hex pairs, preserve whitespace rules and group from either end.
#[test]
fn library_hex() -> TestResult {
    verified_program("library_hex").map(drop)
}
