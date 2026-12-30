//! An object seen at a type with an optional property that its own does not declare.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_decided_difference};

/// Rule: `{ a: number }` handed to a slot of `{ a: number; b?: string }` is the
/// same object, and a `b` written there is the object's.
///
/// Behaviour, against Node: writes on both sides, a missing, an `undefined` and a
/// deleted `b`, `in`, keys, JSON and printing of the object, a list written there
/// and grown later, a class instance, an optional, a union arm and a second, wider
/// view. Type preservation: neither record gets a field, nor an erased one.
#[test]
fn a_property_an_object_does_not_declare_is_written_to_it() -> TestResult {
    let program = verified_program("record_view_absent_property", &[])?;
    for (record, fields) in [
        ("Bare", "a: f64"),
        ("Six", "n: f64"),
        ("Sized_", "size: f64"),
    ] {
        ensure(
            program.contains(&format!("struct {record}Inner {{\n    {fields},\n}}")),
            format!("`{record}` stores what it declares"),
        )?;
    }
    for record in ["Item", "Options", "Named"] {
        ensure(
            program.contains(&format!("struct {record}({record}SmeltView)")),
            format!("`{record}` holds the caller's object"),
        )?;
    }
    Ok(())
}

/// Such an object may hold the property at another type, which the type in between
/// hides: it was built so, or came through `any`, a cast, `JSON.parse`, a spread, a
/// generic function or a list. A test of the property answers what it does in Node,
/// and never throws.
#[test]
fn a_property_held_at_another_type_is_not_read_as_declared() -> TestResult {
    let program = verified_program("record_view_property_held_otherwise", &[])?;
    ensure(
        program.contains("struct OptInner {\n    a: f64,\n    b: Option<JsString>,\n}"),
        "`Opt` is a record of its own",
    )
}

/// So is one that untyped code or a second view gives the property at another type.
#[test]
fn a_property_given_at_another_type_is_not_read_as_declared() -> TestResult {
    let program = verified_program("record_view_property_added_elsewhere", &[])?;
    // Untyped code writes a number to `b`, which a `Text` cannot hold: it shares the object.
    for (record, stored, ty) in [("Text", "TextInner", "JsString"), ("Count", "Count", "f64")] {
        ensure(
            program.contains(&format!(
                "struct {stored} {{\n    a: f64,\n    b: Option<{ty}>,"
            )),
            format!("`{record}` is a record of its own"),
        )?;
    }
    Ok(())
}

/// Rule: a class seen as an object, and then as a type with an optional property the
/// class has no static for, answers that property as absent.
///
/// Behaviour, against Node: such a class, one that has the static, and a literal at
/// the same types. Type preservation: the property keeps its declared type.
#[test]
fn a_class_seen_with_a_property_more_lacks_it() -> TestResult {
    let program = verified_program("class_seen_with_property_more", &[])?;
    ensure(
        program.contains("tag: SmeltPresence<JsString>,"),
        format!("`tag` is a string that may be missing:\n{program}"),
    )
}

/// Rule: a class seen as an object is the class, whatever the types it is handed
/// through: its statics are read and written where they are, and a property it has no
/// static for is one of the class, which code without types sees too.
#[test]
fn a_class_is_given_a_property() -> TestResult {
    let program = verified_program("class_given_a_property", &[])?;
    ensure(
        program.contains("smelt_side_put(&ConfigSmeltStaticSide::class_value(), \"tag\""),
        format!("the class value keeps `tag`:\n{program}"),
    )?;
    ensure(
        program.contains("tag: SmeltPresence<JsString>,"),
        format!("`tag` is a string that may be missing:\n{program}"),
    )
}

/// Rule: a class seen as an object is the class also where the type asks for more than
/// its writable statics: a static method, an accessor, a `readonly` static, its name.
///
/// Behaviour, against Node: writes through such a view reach the class, an inherited
/// method runs with the class as `this`, a setter runs, and a write that only a getter
/// answers, or a getter that throws, reaches the `catch`.
#[test]
fn a_class_is_seen_with_its_members() -> TestResult {
    verified_program("class_seen_with_its_members", &[]).map(drop)
}

/// An interface that asks for a static method, or for the `name` every class has, sees
/// the class itself, in a program where no class has a static property.
#[test]
fn a_class_is_seen_without_static_properties() -> TestResult {
    verified_program("class_seen_without_statics", &[]).map(drop)
}

/// A static holds only values of its own type. A write through a wider view of the
/// class that it has no room for, and a `delete` of it, throw a `TypeError` the program
/// can catch and leave the static as it was, where Node changes it.
#[test]
fn a_static_refuses_what_its_type_lacks() -> TestResult {
    verify_decided_difference("class_static_refuses_a_value")
}

/// Behaviour, against Node: an object literal seen at a type with an optional
/// property more is one object under both names: a write through either is read
/// through the other, and so is the property only one of them declares.
#[test]
fn a_literal_seen_with_a_property_more_is_one_object() -> TestResult {
    verified_program("literal_seen_with_property_more", &[]).map(drop)
}
