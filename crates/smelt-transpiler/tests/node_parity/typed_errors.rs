//! Values of the type `Error` and of the other error classes of the language.

use std::fs;

use smelt_specialize::prereq::missing_prerequisite;

use crate::common::{
    NODE_ORACLE, TestResult, ensure, ensure_eq, node_runs_typescript,
    node_typescript_stdout_in_zone, workspace_root,
};
use crate::{build_fixture, run_in_zone, verified_program};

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

/// `key in error` asks the object: an instance of a subclass has its methods, and an
/// error keeps what it was given. Narrowed by it, the value is still that object.
#[test]
fn members_asked_of_an_error() -> TestResult {
    verified_program("members_asked_of_an_error", &[]).map(drop)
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

/// Behaviour, against Node: the `stack` of an error is a text that begins with its name
/// and its message, and it owns a `cause` only where its options name one.
#[test]
fn error_stacks() -> TestResult {
    verified_program("error_stacks", &[]).map(drop)
}

/// Behaviour, against Node: the same of the program's own error classes, whatever their
/// constructors write, and the `name` a getter of one answers.
#[test]
fn error_class_stacks() -> TestResult {
    verified_program("error_class_stacks", &[]).map(drop)
}

/// Behaviour, against Node: what an error prints, alone, in other values and with the
/// errors it holds. The frames are of the engine that runs the program and not compared.
#[test]
fn printed_errors() -> TestResult {
    let name = "printed_errors";
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &[])?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &expected,
    )?;
    if !node_runs_typescript() {
        return missing_prerequisite(name, NODE_ORACLE);
    }
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    let node =
        node_typescript_stdout_in_zone(&borrowed, "main.ts", smelt_stdlib::NODE_PROFILE_TIMEZONE)?;
    ensure_eq(
        &without_frames(&expected),
        &without_frames(&node),
        "what an error prints",
    )
}

/// The lines of `printed` that are no frame of a stack. A frame that opens the
/// properties of its error leaves the brace.
fn without_frames(printed: &str) -> Vec<&str> {
    printed
        .lines()
        .filter_map(|line| {
            let text = line.trim_start();
            if text.starts_with("... ") && text.contains("matching cause stack trace") {
                return None;
            }
            if !text.starts_with("at ") {
                return Some(line);
            }
            text.ends_with(" {").then_some("{")
        })
        .collect()
}

/// Behaviour, against Node: what describes the `stack` of an error, before and after a
/// write and a definition, and the `code` of a `DOMException`.
#[test]
fn error_descriptors() -> TestResult {
    verified_program("error_descriptors", &[]).map(drop)
}

/// Behaviour, against Node: `Object.getOwnPropertyDescriptors`, called and as a value.
#[test]
fn all_property_descriptors() -> TestResult {
    verified_program("all_property_descriptors", &[]).map(drop)
}

/// Rule: `instanceof` finds what an error is, and only an assertion says it. So the
/// texts of an error the program tests for are read at their type.
///
/// Planted: every conversion an assertion.
#[test]
fn errors_found_by_test() -> TestResult {
    let source = verified_program("errors_found_by_test", &[])?;
    let read = source
        .split_once("fn read(")
        .and_then(|(_, rest)| rest.split_once("\n}\n"))
        .map_or("", |(body, _)| body);
    ensure(
        read.contains(".name()")
            && read.contains(".message()")
            && !read.contains("smelt_get_unknown_field("),
        "the message of a tested error is read without its type",
    )
}

/// Behaviour, against Node: the same beside an assertion, which a thrown value need not
/// meet.
#[test]
fn errors_asserted_or_tested() -> TestResult {
    verified_program("errors_asserted_or_tested", &[]).map(drop)
}

/// Behaviour, against Node: the options of `Error` reach a class without a constructor
/// from a `super` call of a class below it and through a parameter that makes one.
///
/// Planted: no place gives them.
#[test]
fn error_options_given() -> TestResult {
    verified_program("error_options_given", &[]).map(drop)
}

/// Rule: where no place of the program gives such a class the options, its constructor
/// takes the message only.
#[test]
fn error_options_unused() -> TestResult {
    let source = verified_program("error_options_unused", &[])?;
    ensure(
        source.contains("fn new(message: Option<JsString>) -> Self"),
        "an error class takes options nobody gives it",
    )
}
