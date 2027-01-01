//! Records that are objects without a static type, read, written, spread and cloned.

use crate::common::{TestResult, ensure, some_record_stores};
use crate::verified_program;

/// The programs `untyped_build_<use>`, one per use, so that no use makes a record what
/// another needs. Type preservation: `Plain` stores its property at its type.
fn untyped_builds(uses: &[&str]) -> TestResult {
    for use_ in uses {
        let program = verified_program(&format!("untyped_build_{use_}"), &[])?;
        ensure(
            some_record_stores(&program, "size: f64,"),
            format!("`{use_}`: `Plain` stores a number"),
        )?;
    }
    Ok(())
}

/// Rule: A record that is an object without a static type is that object: a write by either
/// name is read by the other, also through a parameter and a list.
#[test]
fn a_record_and_its_untyped_object_are_written_from_both_sides() -> TestResult {
    untyped_builds(&["write_any", "write_record", "argument", "list_item"])
}

/// Rule: A record that is an object without a static type owns the properties its type does
/// not declare, in the order of the object: in JSON, in its keys, printed, in a list.
#[test]
fn a_record_of_an_untyped_object_keeps_what_it_does_not_declare() -> TestResult {
    untyped_builds(&["json", "keys", "printed", "list_json"])
}

/// Rule: A spread of such a record copies every property its object owns, in the order it owns
/// them, among those the literal writes; the copy is an object of its own.
#[test]
fn a_spread_copies_what_an_untyped_object_owns() -> TestResult {
    untyped_builds(&[
        "spread",
        "spread_order",
        "spread_two",
        "spread_wider",
        "spread_own",
    ])
}

/// Rule: `structuredClone` of such a record copies every property its object owns, at any depth,
/// and none that was deleted.
#[test]
fn a_clone_copies_what_an_untyped_object_owns() -> TestResult {
    untyped_builds(&["clone", "clone_deep", "clone_deleted"])
}

/// Rule: An assertion (`raw as Plain`) reads the object in place, as a declared type does: in a
/// returned value, in a list, inside a `try`.
#[test]
fn an_assertion_reads_an_untyped_object_in_place() -> TestResult {
    untyped_builds(&["returned", "asserted_list", "asserted_in_try"])
}

/// Rule: A getter of an object without a static type runs at each read of the record it
/// is, with the object as `this`, and its setter at each write; a copy holds the value.
#[test]
fn a_getter_of_an_untyped_object_runs_at_each_read() -> TestResult {
    let uses = [
        "each_read",
        "and_setter",
        "one_object",
        "of_class",
        "given_member",
        "order",
        "nested",
        "copied",
    ];
    for use_ in uses {
        let program = verified_program(&format!("untyped_getter_{use_}"), &[])?;
        ensure(
            program.contains("tag: Option<JsString>,")
                || program.contains("tag: SmeltPresence<JsString>,")
                || program.contains("tag: SmeltAccessor<Option<JsString>>,"),
            format!("`{use_}`: `Item` stores a text"),
        )?;
        ensure(
            program.contains(": SmeltAccessor<"),
            format!("`{use_}`: `Item` stores the getter"),
        )?;
    }
    Ok(())
}

/// Rule: So does it where the record is also the type that a class instance and an
/// object of another type are seen at.
///
/// Type preservation: the record stores the getter at the property's type.
#[test]
fn a_getter_of_an_untyped_object_runs_through_a_shared_view() -> TestResult {
    let program = verified_program("untyped_getter_seen_twice", &[])?;
    ensure(
        program.contains("struct HasNInner {\n    n: SmeltAccessor<f64>,"),
        "`HasN` stores the getter of a number",
    )?;
    ensure(
        program.contains("struct HasN(HasNSmeltView)"),
        "`HasN` holds the caller's object",
    )
}
