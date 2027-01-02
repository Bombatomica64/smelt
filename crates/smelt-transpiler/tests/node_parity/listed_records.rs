//! `Object.keys`, `values` and `entries` of an object whose type says what it owns.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule (#716): where every object of a record owns just the declared properties, the
/// list is written out from them.
///
/// Behaviour, against Node: integer-like keys come first, an optional property is listed
/// where it is present, a getter runs, and a call among the arguments runs once.
///
/// Type preservation: the values are numbers, and no copy of the object is made.
#[test]
fn a_record_lists_the_properties_it_declares() -> TestResult {
    let source = verified_program("listed_records", &[])?;
    ensure(
        source.contains("vec![t.food, t.rent]"),
        format!("the values are not read from the fields:\n{source}"),
    )
}

/// Rule (#716): an object that may own more, or hold it otherwise, is asked itself.
///
/// Behaviour, against Node: an object of a wider type, a class instance, a property added
/// through `any`, one `JSON.parse` brought, a value of another type, another order of the
/// properties, and a class seen as an object.
///
/// Type preservation: a record that is never wider lists its fields in the same program.
#[test]
fn an_open_record_is_asked_what_it_owns() -> TestResult {
    let source = verified_program("listed_open_records", &[])?;
    ensure(
        source.contains("vec![own.x, own.w]"),
        format!("a record that is never wider lost its types:\n{source}"),
    )
}

/// Rule (#716): an object that lost, hid or gained a property, or came from elsewhere,
/// is asked itself.
///
/// Behaviour, against Node: `delete`, `defineProperty` and `assign` through `any`, a spread
/// or a clone of a wider object, `fromEntries`, an empty object filled later, a missing
/// argument, a union and an intersection.
#[test]
fn an_object_that_was_changed_is_asked_what_it_owns() -> TestResult {
    verified_program("listed_changed_records", &[]).map(drop)
}

/// Rule (#716): the keys are the names of the source, and a property is listed where the
/// object has it as an enumerable one.
///
/// Behaviour, against Node: `userId` beside `user_id`, names that are no identifiers, an
/// optional camelCase property present and absent, a property made not enumerable, and a
/// getter, which the keys do not call and the values call once.
#[test]
fn the_keys_are_the_names_of_the_source() -> TestResult {
    verified_program("listed_names", &[]).map(drop)
}

/// Rule: a type that names members (`Pick`, `Omit`, `Money["totalCost"]`) finds those of
/// the source, where the Rust fields are spelled otherwise.
#[test]
fn a_type_finds_the_members_it_names() -> TestResult {
    verified_program("members_named_in_types", &[]).map(drop)
}

/// Rule (#716): a record written at a key that may be any text is asked what it owns, and
/// one written only at names of its own lists its fields.
///
/// Behaviour, against Node: an interface, a class, that class seen as an interface and a
/// union keep the property; `toString` and `constructor` are listed only where the object
/// has its own. An object lists no method, accessor or static.
///
/// Planted: a key that can be an enum counted as any text, which asks `plain`.
#[test]
fn a_record_written_at_a_text_key_lists_what_it_kept() -> TestResult {
    let source = verified_program("listed_kept_keys", &[])?;
    ensure(
        source.contains(r#"vec![smelt_text!("a").clone(), smelt_text!("b").clone()]"#),
        format!("a record written at its own names lost its types:\n{source}"),
    )
}

/// Rule (#716): a key may be any text when it is no constant, no enum and no number: one that
/// was `any`, and one that is read in the place it is used. The record keeps what is written
/// there, and a read at such a key finds it.
///
/// Planted: only a key in a local counted, which leaves out `extra` of `inline`.
#[test]
fn a_key_that_was_any_may_be_any_text() -> TestResult {
    verified_program("listed_any_keys", &[]).map(drop)
}
