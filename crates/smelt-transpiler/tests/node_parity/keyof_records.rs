//! `record[key]` where `key` is one of the record's own keys.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a `keyof` read and write reach the named field
/// whatever its type is: a literal union, an optional or nullable field, a
/// union, a list, a callback. A write to an optional or union field used to be
/// dropped, and a read of a record with one gave `undefined`.
///
/// Type preservation, on the same source: a key declared as some names, or taken by a
/// generic read, is their enum; that of `put`, which is given other text too, stays text. A
/// read whose key names only some of the fields has the type of those, though another field
/// holds a callback, whose union with the rest is erased.
#[test]
fn keyof_record_keys() -> TestResult {
    let program = verified_program("keyof_record_keys", &[])?;
    for (name, signature) in [
        ("put", "key: JsString"),
        ("read", "key: BothOrIdOrLimitOrMore)"),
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

/// Behaviour, against Node: the items of lists written `as const`, and of one with a
/// declared type, name the fields of an object, in functions and at the top level.
///
/// Type preservation, on the same source: an item is an enum, so no field is looked for by
/// its text.
#[test]
fn as_const_keys() -> TestResult {
    let program = verified_program("as_const_keys", &[])?;
    for list in [
        "SmeltList<GetOrPost>",
        "SmeltList<LargeOrSmall>",
        "SmeltList<Level>",
    ] {
        ensure(program.contains(list), format!("no list is a `{list}`"))?;
    }
    ensure(
        !program.contains("match smelt_key.as_str()"),
        "a field is looked for by its text",
    )
}

/// Behaviour, against Node: generic readers and writers of `T[K]`, each at two record
/// types and at fields of several types, and a key that names fields of two types.
///
/// Type preservation, on the same source: each body matches the names of the fields that have the
/// type it reads, and no others.
#[test]
fn keyof_typed_columns() -> TestResult {
    let program = verified_program("keyof_typed_columns", &[])?;
    for (name, arms) in [
        (
            "column_at_0",
            "IdOrQty::Id => closure_arg_0.0.id.get(), IdOrQty::Qty =>",
        ),
        ("column_at_1", "{ Name::Name =>"),
        ("column_at_2", "{ NameOrNote::Name =>"),
        ("column_at_3", "{ People::People =>"),
        ("column_at_4", "{ IdOrName::Name =>"),
        (
            "swap_at_0",
            "IdOrQty::Id => { row.0.id.set(smelt_keyed_value); }",
        ),
    ] {
        let text = generated_fn(&program, name)?;
        ensure(
            text.contains(arms) && !text.contains("SmeltUnknown") && !text.contains("_ =>"),
            format!("`{name}` does not read the fields of one type:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a key from JSON given to a generic function, which names a field
/// of the type the call claims, one of another type, or none: a read, a write, two keys at
/// once, and a call inside a `try`.
///
/// Type preservation, on the same source: the call tests the key, the name of a field of
/// that type goes to the typed body as its enum, and any other text to the erased one.
#[test]
fn keyof_keys_tested_at_calls() -> TestResult {
    let program = verified_program("keyof_keys_tested_at_calls", &[])?;
    ensure(
        program.contains("smelt_refuse_claim(\"string | undefined\""),
        "a value that the claimed type does not have is not refused",
    )?;
    let text = generated_fn(&program, "first")?;
    ensure(
        text.contains("IdOrQty::Id") && text.contains("column_at_") && text.contains("column("),
        format!("the key is not tested at the call:\n{text}"),
    )
}

/// Rule: a generic read by a key of a field that an object can lack, because an assertion
/// made it without that field, answers what is there.
///
/// Behaviour, against Node: such a field beside one of the same type that is always there,
/// through a key that is written and one from JSON, after a write, and where no
/// field is always there.
///
/// Type preservation, on the same source: the field that is always there is read through
/// the typed body.
#[test]
fn keyof_missing_fields() -> TestResult {
    let program = verified_program("keyof_missing_fields", &[])?;
    let text = generated_fn(&program, "get_at_0")?;
    ensure(
        !text.contains("SmeltUnknown") && !text.contains(".name"),
        format!("`get_at_0` is not the body for the fields that are there:\n{text}"),
    )
}

/// Rule: a function that reads or writes a record of its type parameter at a `keyof` of it
/// has a body for each record type, though its calls are typed without.
///
/// Behaviour, against Node: a total of number, boolean, text and absent fields, a key and a
/// list of keys, a copied field, a key from JSON that names one or none, and a getter.
///
/// Type preservation, on the same source: the total of number fields adds numbers, with a
/// `match` on the key and nothing erased, and a copy writes the field itself.
#[test]
fn keyof_totals() -> TestResult {
    let program = verified_program("keyof_totals", &[])?;
    for (name, arm) in [
        ("total_at_0", "IdOrPriceOrQty::Qty => "),
        ("total_at_1", "::Seconds =>"),
        ("copy_field_at_1", "IdOrPriceOrQty::Price => {"),
    ] {
        let text = generated_fn(&program, name)?;
        ensure(
            text.contains(arm) && !text.contains("SmeltUnknown"),
            format!("`{name}` does not use the fields:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: counts, sorts and partial copies by a key, each of two record
/// types.
///
/// Type preservation, on the same source: each function has one body for a record type,
/// however often it is called with it.
#[test]
fn keyof_two_records() -> TestResult {
    let program = verified_program("keyof_two_records", &[])?;
    for (name, rows) in [
        ("count_by_at_0", "&SmeltList<Sale>"),
        ("count_by_at_1", "&SmeltList<Person>"),
        ("sort_rows_at_0", "-> SmeltList<Sale>"),
        ("sort_rows_at_1", "-> SmeltList<Person>"),
    ] {
        let text = generated_fn(&program, name)?;
        ensure(
            text.contains(rows) && !text.contains(": SmeltUnknown"),
            format!("`{name}` is not the body for `{rows}`:\n{text}"),
        )?;
    }
    ensure(
        !program.contains("count_by_at_2(") && !program.contains("sort_rows_at_2("),
        "calls at one record type do not share its body",
    )
}
