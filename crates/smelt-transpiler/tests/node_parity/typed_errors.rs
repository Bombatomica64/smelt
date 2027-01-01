//! Values of the type `Error` and of the other error classes of the language.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node, and the generated types: a value of the type `Error` is an
/// error, also in a list, a map, a field and an optional, and is the same object
/// after a `throw` and a `catch`.
#[test]
fn typed_errors() -> TestResult {
    let source = verified_program("typed_errors", &[])?;
    ensure(
        source.contains("fn caught(kind: f64) -> Result<SmeltError,")
            && source.contains("last: Option<SmeltError>"),
        "a declared `Error` lost its type",
    )
}

/// Behaviour, against Node: errors a promise rejects with, a clone and a spread of one,
/// the options of one, and what is thrown and is no error.
#[test]
fn error_values() -> TestResult {
    verified_program("error_values", &[]).map(drop)
}

/// Behaviour, against Node: a value of no type is given to the arm of a union it is of,
/// and `Object.assign` writes onto the error itself.
#[test]
fn error_unions() -> TestResult {
    verified_program("error_unions", &[]).map(drop)
}

/// Behaviour, against Node: a thrown value that is no error, asserted to be one, reads
/// as it is where the use takes any value.
#[test]
fn asserted_errors() -> TestResult {
    verified_program("asserted_errors", &[]).map(drop)
}

/// Behaviour, against Node: a class of the program named as one of the language keeps
/// its own properties, an error is present in both layers of an optional, and a closure
/// over a borrowed list compiles where a name is read off an error.
#[test]
fn errors_of_their_own_name() -> TestResult {
    verified_program("errors_of_their_own_name", &[]).map(drop)
}
