//! `typing.Literal`.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// `Literal[v1, v2]` is the type its values have.
///
/// Rule: the Rust type of a `Literal` is that of its values: an enum of the texts
/// for strings, a generated enum for values of several types, `Option` beside
/// `None`, the enum for an enum member. `ty` spells what a body returns that
/// way too: `-> int | str` returning a string literal is `int |
/// Literal["neg"]`. Read as a class named `Literal`, it made the return a
/// union with no Rust storage, erased at every call.
///
/// Requirements: `CPython`'s output for a declared, aliased, defaulted,
/// inferred and mixed `Literal`, and one whose text holds a comma; type
/// preservation: no function of the program erases a value. Planted defect (2026-12-22,
/// restored after): without the `Literal` rule this program is refused.
#[test]
fn literal_types() -> TestResult {
    let program = verified_program("literal_types")?;
    for (function, returned) in [
        ("pick", "-> SmeltUnion"),
        ("mixed", "-> SmeltUnion"),
        ("maybe", "-> Option<Yes>"),
        ("comma", "-> ABOrC"),
    ] {
        let text = generated_fn(&program, function)?;
        ensure(
            text.contains(returned) && !text.contains("nknown"),
            format!("`{function}` does not answer a typed `{returned}`:\n{text}"),
        )?;
    }
    let caller = generated_fn(&program, "main")?;
    ensure(
        !caller.contains("nknown"),
        format!("a `Literal` value is erased:\n{caller}"),
    )
}

/// Type preservation: a text the checker calls a `LiteralString` (a method of a
/// literal answers one), or that the source declares so, is a `str`.
#[test]
fn a_text_of_literals_is_a_str() -> TestResult {
    let program = verified_program("text_of_literals")?;
    for function in ["after", "plain", "table"] {
        let text = generated_fn(&program, function)?;
        ensure(
            text.contains("-> String") && !text.contains("nknown"),
            format!("`{function}` does not answer a `String`:\n{text}"),
        )?;
    }
    Ok(())
}
