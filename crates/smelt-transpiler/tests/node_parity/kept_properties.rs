//! Properties that hold a value their declared type does not have.

use crate::common::TestResult;
use crate::{build_fixture, run_in_zone, verify_node_parity};

/// Rule (#714, #846): a use that takes any value reads what the property holds;
/// one that takes a wider type reads it at that type.
///
/// Behaviour, against Node, for an object with an index signature and for a plain
/// record written through a wider interface: text, `typeof`, comparisons, truth,
/// `??`, `?:`, wider locals, arguments and list elements, and JSON.
#[test]
fn a_use_of_any_value_reads_what_is_held() -> TestResult {
    verify_node_parity("kept_property_uses")?;
    verify_node_parity("kept_property_texts")
}

/// Rule (#714, #846): the same uses in an optional chain, a predicate, a method, an
/// `async` function, a generator and a `try`.
///
/// Behaviour, against Node. `filter((o) => o.count)` folded the truth of what it
/// returns into the declared type.
#[test]
fn a_use_of_any_value_may_be_anywhere() -> TestResult {
    verify_node_parity("kept_property_chains")?;
    verify_node_parity("kept_property_predicates")?;
    verify_node_parity("kept_property_in_try")?;
    verify_node_parity("kept_property_in_blocks")
}

/// Rule (#714): code that reads a property of an object that keeps nothing uses the
/// property's own field, and what the object keeps otherwise.
///
/// Behaviour, against Node, for objects of both kinds read by the same code: kept,
/// put back, deleted, changed in a loop or between two reads, in a `try`, through an
/// optional chain, in a class and its subclass, and two properties of which one is kept.
#[test]
fn objects_that_keep_a_value_and_others_are_read_by_the_same_code() -> TestResult {
    verify_node_parity("kept_property_beside")
}

/// Behaviour, against Node, for a fallback over a property that is kept: `??`, `||`,
/// `&&` and `?:`, on the property or on an optional chain, one inside another, and
/// `typeof` of one. Such a value is nobody's text or number until a use says so.
#[test]
fn a_fallback_hands_on_what_the_object_keeps() -> TestResult {
    verify_node_parity("kept_property_fallbacks")
}

/// On purpose not what Node prints. Arithmetic, and a local, an argument, a list
/// or a member read of the declared type, throw a catchable `TypeError` where the
/// property holds another value, as does a wider type that has no such value either.
/// Only the uses that take any value answer it. A default replaces `undefined`
/// alone: a kept `null` is no number.
#[test]
fn a_use_of_the_declared_type_throws() -> TestResult {
    let name = "kept_property_typed_uses";
    let (_, project) = build_fixture(name, &[])?;
    let refused = |used: &str, property: &str, held: &str| {
        format!("{used} property '{property}' holds {held}, which its declared type does not allow")
    };
    let lines = [
        refused("arithmetic", "count", "a string"),
        refused("local", "count", "a string"),
        refused("argument", "count", "a string"),
        refused("list", "count", "a string"),
        "any use five".to_owned(),
        refused("deleted", "count", "undefined"),
        "any use undefined".to_owned(),
        "written again 5".to_owned(),
        refused("plain", "count", "a string"),
        refused("length", "tag", "an array"),
        refused("narrower", "count", "a string"),
        "any use six".to_owned(),
        refused("fallback", "name", "5"),
        refused("chain fallback", "name", "5"),
        refused("or", "name", "5"),
        refused("conditional", "name", "5"),
        refused("fallback argument", "size", "a string"),
        refused("fallback arithmetic", "size", "a string"),
        "fallback any use 5".to_owned(),
        "fallback of null 7".to_owned(),
        refused("default of null", "v", "null"),
    ];
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!("{}\n", lines.join("\n")),
    )
}

/// Rule (#714): the program that is emitted names only types that its table has.
///
/// Behaviour, against Node: an `any` parameter that is only passed on becomes a type
/// parameter, a type nothing spelled before. Planning which properties are kept dropped
/// it from the table, and the build stopped at the `await` of what the call answers.
#[test]
fn a_kept_property_beside_an_untyped_parameter_builds() -> TestResult {
    verify_node_parity("kept_property_awaited")
}
