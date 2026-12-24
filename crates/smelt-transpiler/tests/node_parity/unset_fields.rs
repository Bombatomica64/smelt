//! Class fields read, or needed as a default value, before they are set.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_decided_difference};

/// The generated user code of the fixture `name`, which answers as Node does.
fn user_code(name: &str) -> TestResult<String> {
    let program = verified_program(name, &[])?;
    let code = program.split_once(smelt_codegen_rust::PRELUDE_END_MARKER);
    Ok(code.map_or(program.as_str(), |(_, text)| text).to_owned())
}

/// Rule: a field on a cycle of default values that a constructor leaves unset
/// when it hands `this` out is stored as an `Option`, and reads as `undefined`.
///
/// Behaviour, against Node: `this` read by a method before, around and after the
/// store, a store in one branch, a store in a `try` that fails, and a closure made
/// before the store.
#[test]
fn unset_fields_handed_out() -> TestResult {
    let code = user_code("unset_fields_handed_out")?;
    for field in ["q: Option<Seen>", "p: Option<Part>", "r: Option<Risk>"] {
        ensure(code.contains(field), format!("no `{field}`:\n{code}"))?;
    }
    ensure(
        code.contains("h: Holder,") && code.contains("w: Whole,"),
        format!("a field that needs no option is one:\n{code}"),
    )
}

/// Rule: the same across a class hierarchy, a generic class, a class that is its
/// own field, an initializer that hands `this` on, and an interface whose field a
/// getter answers.
#[test]
fn unset_fields_across_classes() -> TestResult {
    let code = user_code("unset_fields_across_classes")?;
    ensure(
        code.contains("self_: Option<Me>"),
        format!("`self` has a default without an end:\n{code}"),
    )
}

/// Rule: what a constructor stores on every way before `this` is used is part of
/// the struct literal, and no default is made for it.
///
/// Behaviour, against Node: the order the values are computed in, stores in both
/// branches, in and after a loop, a constructor that throws, and cycles built with
/// `!` fields.
#[test]
fn unset_fields_settled() -> TestResult {
    let code = user_code("unset_fields_settled")?;
    ensure(
        code.contains("left: Leaf,") && !code.contains("left: Default::default()"),
        format!("a settled field starts as a made-up value:\n{code}"),
    )
}

/// Behaviour, against Node: every reader that has a place for `undefined` gets it,
/// and a member access or a call of it throws the `TypeError` before the
/// arguments run.
#[test]
fn unset_fields_read() -> TestResult {
    verified_program("unset_fields_read", &[]).map(drop)
}

/// Behaviour, against Node: the cycle collector takes objects on such cycles apart.
#[test]
fn unset_fields_collected() -> TestResult {
    verified_program("unset_fields_collected", &[]).map(drop)
}

/// Behaviour, against Node: `JSON.parse(..) as A` whose text leaves the field out.
#[test]
fn unset_fields_parsed() -> TestResult {
    verified_program("unset_fields_parsed", &[]).map(drop)
}

/// A required parameter, return value, list element, map value or record field has
/// no place for `undefined`: the read throws there, where Node hands it on.
#[test]
fn unset_fields_required_slots() -> TestResult {
    verify_decided_difference("unset_fields_required_slots")
}
