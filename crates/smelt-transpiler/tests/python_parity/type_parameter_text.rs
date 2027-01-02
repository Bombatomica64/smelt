//! `print`, `str`, `repr` and an f-string of a value whose type is a type
//! parameter.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: the text of a `bool`, a `float`, an `int`, a
/// `str`, `None`, a container, a dataclass and a class with its own `__str__`,
/// each passed as a type parameter, alone, as `T | None` and as the items of a
/// list, a tuple and a dict; in `print` with separators, `%s`, a padded f-string
/// and an exception's arguments; in a lambda and a nested function.
///
/// Type preservation: the type argument writes the text, so every function
/// stays generic and nothing of theirs reaches the erased runtime.
#[test]
fn text_of_a_type_parameter() -> TestResult {
    let program = verified_program("type_parameter_text")?;
    for name in [
        "show",
        "texts",
        "several",
        "maybe",
        "items",
        "pair",
        "entries",
        "failing",
        "failing_two",
        "through",
        "nested",
        "join",
        "joined",
        "as_texts",
        "mapped",
        "logged",
        "nestlist",
        "fun",
        "padded",
    ] {
        let (_, generic) = program
            .split_once(&format!("pub(crate) fn {name}<"))
            .ok_or_else(|| format!("`{name}` is no longer generic"))?;
        let body = generic
            .split_once("{\n")
            .and_then(|(_, rest)| rest.split("\n}\n").next())
            .ok_or_else(|| format!("`{name}` has no body"))?;
        ensure(
            !body.contains("nknown") && !body.contains("SmeltPyValue"),
            format!("a type parameter was erased to write its text:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a generic body writes numbers, texts, containers
/// and instances, and raises with them.
///
/// Type preservation: where it asks no more of them, the program has no untyped value.
#[test]
fn type_parameters_only_written() -> TestResult {
    let program = verified_program("type_parameters_only_written")?;
    ensure(
        !program.contains("enum SmeltPyValue"),
        "writing a value of a type parameter takes the untyped runtime",
    )?;
    ensure(
        program.contains("SmeltPyRepr + 'static"),
        "a type parameter does not say that its values have a text",
    )
}

/// Behaviour, against `CPython`: a function that a generic body writes, in a container
/// too, is `<function ...>`.
#[test]
fn functions_written_by_type_parameters() -> TestResult {
    verified_program("functions_written_by_type_parameters").map(drop)
}
