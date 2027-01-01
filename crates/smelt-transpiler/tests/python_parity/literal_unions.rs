//! Unions of string literals that are Rust enums.

use crate::common::{TestResult, ensure, ensure_stores_among, some_record_stores};
use crate::verified_program;

/// Asserts that fixture `name` prints what `CPython` does and has each of `lines`.
fn verified_layout(name: &str, lines: &[&str]) -> TestResult<String> {
    let program = verified_program(name)?;
    for line in lines {
        ensure(
            program.contains(line) || some_record_stores(&program, line),
            format!("the program lacks `{line}`"),
        )?;
    }
    Ok(program)
}

/// Behaviour, against `CPython`: variables, parameters, results and attributes of a
/// `Literal` of strings, with texts from inside and outside it, beside `None`, and given
/// to other unions.
///
/// Layout, on the same source: what only texts of its union get into is the enum, and
/// what `# type: ignore` or an `Any` can put any text into is a string.
#[test]
fn literal_unions() -> TestResult {
    let program = verified_layout(
        "literal_unions",
        &[
            "fn swap(mode: Mode) -> Mode {",
            "fn widen(mode: Mode) -> Wider {",
            "fn maybe(n: &SmeltPyInt) -> Option<Mode> {",
            "fn checked(word: String) -> Mode {",
            // It is called through a variable of type `Callable`.
            "fn held(mode: Mode) -> Mode {",
        ],
    )?;
    ensure_stores_among(&program, "Car", &["mode: Mode,"])?;
    ensure_stores_among(&program, "Spilled", &["mode: String,"])
}

/// Behaviour, against `CPython`: an attribute declared by its first store, in a derived
/// class, a `NamedTuple` and a `TypedDict`; and the value of one as an `object`, a type
/// parameter, a dictionary key, a list item, and in `json.dumps`.
#[test]
fn literal_union_values() -> TestResult {
    let program = verified_layout(
        "literal_union_values",
        &[
            // `self.spare = spare`.
            "spare: Option<Mode>,",
            "level: Level,",
            "struct Pair {\n    mode: Mode,",
        ],
    )?;
    // One of it is an `Any`.
    ensure_stores_among(&program, "Told", &["mode: String,"])
}

/// Behaviour, against `CPython`: literal unions inside lists, dictionaries, sets, tuples,
/// callables, generic classes, generators and coroutines, and in overridden methods.
///
/// Layout, on the same source: each holds the enum, but for a list that an `Any` is
/// added to and a pair that is ordered against one with another text.
#[test]
fn literal_unions_inside() -> TestResult {
    let program = verified_layout(
        "literal_unions_inside",
        &[
            "    modes: SmeltList<Mode>,\n    by: SmeltRecord<String, Mode>,\n    pair: (Mode, String),",
            // The method has a body only in the derived class.
            "fn kind(&self, key: Key) -> Mode {",
            "fn both(&self, key: Key) -> Result<SmeltList<Mode>, ",
            "::std::rc::Rc<dyn Fn(Mode) -> Mode>",
        ],
    )?;
    // One of them is an `Any`.
    ensure_stores_among(&program, "Told", &["modes: SmeltList<String>,"])
}
