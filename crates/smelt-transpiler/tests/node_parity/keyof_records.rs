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

/// Behaviour, against Node: a write at a key from JSON that names no field is kept by an
/// object that can hold it, as a statement, as a value, through a field and a list item,
/// and inside a `try`. It used to be dropped.
#[test]
fn keyof_kept_keys() -> TestResult {
    verified_program("keyof_kept_keys", &[]).map(|_| ())
}

/// Behaviour: a write at a key that names no field is kept, as Node does, or throws a
/// `TypeError` that the program can catch. The fixture prints only whether it was lost.
#[test]
fn keyof_wrong_keys() -> TestResult {
    verified_program("keyof_wrong_keys", &[]).map(|_| ())
}

/// Behaviour, against Node: generic readers and writers of `T[K]`, each at two record
/// types and at fields of several types, and a key that names fields of two types.
///
/// Type preservation, on the same source: no body reads an erased record.
#[test]
fn keyof_typed_columns() -> TestResult {
    let program = verified_program("keyof_typed_columns", &[])?;
    for name in ["column", "pluck", "swap"] {
        let text = generated_fn(&program, name)?;
        ensure(
            !text.contains("SmeltUnknown"),
            format!("`{name}` reads an erased record:\n{text}"),
        )?;
    }
    Ok(())
}
