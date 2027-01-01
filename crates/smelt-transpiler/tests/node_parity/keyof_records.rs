//! `record[key]` where `key` is one of the record's own keys.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a `keyof` read and write reach the named field
/// whatever its type is: a literal union, an optional or nullable field, a
/// union, a list, a callback. A write to an optional or union field used to be
/// dropped, and a read of a record with one gave `undefined`.
///
/// Type preservation, on the same source: a generic key is text, a key declared as
/// some names is their enum, and a read whose key names only some of the fields has
/// the type of those, though another field holds a callback, whose union with the
/// rest is erased.
#[test]
fn keyof_record_keys() -> TestResult {
    let program = verified_program("keyof_record_keys", &[])?;
    for (name, signature) in [
        ("put", "key: JsString"),
        ("read", "key: &JsString)"),
        ("some", "key: LimitOrSize) -> Option<f64>"),
        ("plus", "key: Size) -> f64"),
    ] {
        let text = generated_fn(&program, name)?;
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
    let one = generated_fn(&program, "one")?;
    ensure(
        one.contains("match smelt_key {") && !one.contains("SmeltUnknown"),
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

/// Behaviour, against Node: a key that is one of some names reads and writes the field
/// it names: an optional one without a value, one of an object held by several names, an
/// inherited one. A setter and a getter run once, and a property with only a getter
/// refuses the write. A write by a setter's name used to be dropped, and a read of a
/// class that may be absent gave `undefined`.
///
/// Type preservation, on the same source: such a read or write is a `match` on the enum
/// with an arm for each of its names and no other, and no text is made of the key.
#[test]
fn keyof_enum_keys() -> TestResult {
    let program = verified_program("keyof_enum_keys", &[])?;
    for (name, first, second) in [
        ("size", "IdOrLimit::Id =>", "IdOrLimit::Limit =>"),
        ("store", "IdOrLimit::Id =>", "IdOrLimit::Limit =>"),
        ("label", "NameOrNote::Name =>", "NameOrNote::Note =>"),
    ] {
        let text = generated_fn(&program, name)?;
        ensure(
            text.contains("match smelt_key {")
                && text.contains(first)
                && text.contains(second)
                && !text.contains("_ =>")
                && !text.contains("SmeltUnknown")
                && !text.contains(".text()"),
            format!("`{name}` does not dispatch on the names of its key:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a key from JSON that names no property reads `undefined`
/// where the read has room for it, and a getter it names runs once.
#[test]
fn keyof_keys_from_json() -> TestResult {
    verified_program("keyof_keys_from_json", &[]).map(|_| ())
}
