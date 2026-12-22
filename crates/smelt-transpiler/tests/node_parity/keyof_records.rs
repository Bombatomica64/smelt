//! `record[key]` where `key` is one of the record's own keys.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The generated function `name`, up to the closing brace of its body.
fn function<'program>(program: &'program str, name: &str) -> TestResult<&'program str> {
    let start = program
        .find(&format!("fn {name}("))
        .ok_or_else(|| format!("no function `{name}` in:\n{program}"))?;
    let text = program.get(start..).unwrap_or_default();
    Ok(text
        .find("\n}")
        .and_then(|end| text.get(..end))
        .unwrap_or(text))
}

/// Behaviour, against Node: a `keyof` read and write reach the named field
/// whatever its type is: a literal union, an optional or nullable field, a
/// union, a list, a callback. A write to an optional or union field used to be
/// dropped, and a read of a record with one gave `undefined`.
///
/// Type preservation, on the same source: the key is text, and a read whose key
/// names only some of the fields has the type of those, though another field
/// holds a callback, whose union with the rest is erased.
#[test]
fn keyof_record_keys() -> TestResult {
    let program = verified_program("keyof_record_keys", &[])?;
    for (name, signature) in [
        ("put", "key: JsString"),
        ("read", "(key: JsString)"),
        ("some", "(key: JsString) -> Option<f64>"),
        ("plus", "(key: JsString) -> f64"),
    ] {
        let text = function(&program, name)?;
        ensure(
            text.contains(signature),
            format!("`{name}` is not `{signature}`:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: generic `K extends keyof S` readers, declared at
/// the top, nested and as arrow functions, over interfaces and classes.
#[test]
fn keyof_record_reads() -> TestResult {
    verified_program("keyof_record_reads", &[]).map(|_| ())
}

/// Behaviour, against Node: a field that is `undefined` and one that is `null`
/// stay apart when read through a `keyof` key, also through `?.` on an absent
/// record. Every such read used to answer `undefined`.
///
/// Type preservation, on the same source: the read is a match over the fields.
#[test]
fn keyof_absent_fields() -> TestResult {
    let program = verified_program("keyof_absent_fields", &[])?;
    let one = function(&program, "one")?;
    ensure(
        one.contains("match smelt_key.as_str()") && !one.contains("SmeltUnknown"),
        format!("the read does not dispatch on the typed fields:\n{one}"),
    )
}

/// Behaviour, against Node: `Partial` of a nullable field tells a missing field
/// from a `null` one, `Required` keeps `null`, and arithmetic on a field that
/// admits both absences reads the number (such a program did not compile).
#[test]
fn nullable_optional_fields() -> TestResult {
    verified_program("nullable_optional_fields", &[]).map(|_| ())
}
