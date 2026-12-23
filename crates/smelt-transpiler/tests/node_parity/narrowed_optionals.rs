//! Generic functions that read an optional `T` a presence test narrowed.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: every shape a presence test takes (`=== null`,
/// `=== undefined`, `== null`, `!v`, `&&`, `||`, an early return, a throw, a
/// `continue`), the caller's object handed back, a `T` that itself holds
/// `null` or `undefined`, and an absent value that is asserted (`v!`, `v as
/// T`) and goes on unchanged.
///
/// Type preservation, on the same source: a function whose reads are all
/// proven is emitted generic. One that asserts keeps the erased carrier, the
/// only place its absent value fits.
#[test]
fn narrowed_optional_generics() -> TestResult {
    let program = verified_program("narrowed_optional_generics", &[])?;
    for name in [
        "or_else",
        "early",
        "loose",
        "both",
        "either",
        "truthy",
        "must",
        "each",
        "first_present",
    ] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}<T: ")),
            format!("`{name}` lost its type parameter:\n{program}"),
        )?;
    }
    for name in ["assert_present", "assert_given"] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}(v: Option<SmeltUnknown>)")),
            format!("`{name}` cannot hand an absent value on:\n{program}"),
        )?;
    }
    Ok(())
}

/// The generated text of the function `name`.
fn function_text<'text>(program: &'text str, name: &str) -> TestResult<&'text str> {
    let start = program
        .find(&format!("fn {name}("))
        .ok_or_else(|| format!("no function `{name}`"))?;
    let body = program.get(start..).unwrap_or_default();
    let end = body.find("\n}").unwrap_or(body.len());
    Ok(body.get(..end).unwrap_or_default())
}

/// How often `text` unwraps a narrowed optional.
fn unwraps(text: &str) -> usize {
    text.matches("absent after narrowing").count()
}

/// Behaviour, against Node: a value a presence test narrowed is passed to a
/// function, a constructor and a method; and the reads nothing proves, which no
/// default may stand in for: an omitted parameter before a defaulted one, a
/// predicate returning an optional, and a missing key inside a list.
///
/// Type preservation, on the same source: no payload type gains a default to
/// stand in for an absent argument.
#[test]
fn narrowed_optional_arguments() -> TestResult {
    let program = verified_program("narrowed_optional_arguments", &[])?;
    let pass = function_text(&program, "pass")?;
    ensure(
        unwraps(pass) > 0 && !pass.contains("unwrap_or_default"),
        format!("an absent argument would become a default:\n{pass}"),
    )
}

/// Behaviour, against Node: several reads of one narrowed optional, across a
/// loop, on one path only, around a write, and in a loop that writes what it
/// tests.
///
/// Type preservation, on the same source: an optional its test proves present
/// for the rest of the function is unwrapped once.
#[test]
fn narrowed_optional_reads() -> TestResult {
    let program = verified_program("narrowed_optional_reads", &[])?;
    for name in ["fill", "sum"] {
        let text = function_text(&program, name)?;
        ensure(
            unwraps(text) == 1,
            format!("`{name}` does not unwrap its optional once:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a parameter default, whether the type's zero value
/// or another, taken for an omitted argument and for `undefined`, in every kind
/// of function and for every binding pattern.
///
/// Type preservation, on the same source: a default that is the type's zero
/// value leaves the parameter's type plain.
#[test]
fn parameter_defaults() -> TestResult {
    let program = verified_program("parameter_defaults", &[])?;
    for (name, param) in [("arrow", "Opts"), ("filled", "Option<Opts>")] {
        ensure(
            program.contains(&format!(
                "let {name}: ::std::rc::Rc<dyn Fn(JsString, {param}) ->"
            )),
            format!("`{name}` does not take its options as `{param}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a record parameter whose body tests that it is
/// there sees an absent argument, and fails where the test does not reach.
///
/// Type preservation, on the same source: the parameter is an optional record,
/// not an erased value.
#[test]
fn presence_tested_records() -> TestResult {
    let program = verified_program("presence_tested_records", &[])?;
    for name in ["size", "first"] {
        ensure(
            program.contains(&format!(
                "fn {name}(obj: Option<SmeltRecord<JsString, f64>>"
            )),
            format!("`{name}` cannot hold an absent record:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a regex match joined with a list of strings, an
/// empty list and `null`, and one used as the `string[]` it is declared to be.
///
/// Type preservation, on the same source: the join is the match's typed array
/// view.
#[test]
fn match_array_joins() -> TestResult {
    let program = verified_program("match_array_joins", &[])?;
    let get = function_text(&program, "get")?;
    ensure(
        get.contains("pattern: Option<SmeltList<Option<JsString>>>"),
        format!("the match and the lists do not share a typed list:\n{get}"),
    )
}
