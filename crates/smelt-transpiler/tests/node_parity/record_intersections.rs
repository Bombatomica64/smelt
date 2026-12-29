//! An intersection of records is the interface that extends them all: one
//! struct, whose views share its properties, and never an erased value.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Runs `fixture`, which imports `modules`, against Node, and checks that its
/// program holds every one of `typed`.
fn verified_with(fixture: &str, modules: &[&str], typed: &[&str]) -> TestResult {
    let program = verified_program(fixture, modules)?;
    for expected in typed {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// A write through a view of the value reaches the value: from a callee, a
/// closure, a list, a map, a nullable variable and a class property. Literals,
/// spreads and `JSON.parse` build it.
#[test]
fn a_write_through_a_view_reaches_the_value() -> TestResult {
    verified_with(
        "record_intersection_views",
        &[],
        &["fn meet(o: &SmeltRecord"],
    )
}

/// A property that several members declare has the intersection of their types,
/// and is required when one of them requires it.
#[test]
fn a_shared_property_has_the_intersection_of_its_types() -> TestResult {
    verified_with(
        "record_intersection_shared_properties",
        &[],
        &["fn no(x: JsString) -> JsString", "fn later(l: &SmeltRecord"],
    )
}

/// `(A | B) & C` is `(A & C) | (B & C)`, without the arms no value can have.
#[test]
fn an_intersection_with_a_union_distributes() -> TestResult {
    verified_with(
        "record_intersection_unions",
        &[],
        &["fn two(t: &SmeltUnion"],
    )
}

/// Members at type arguments, and `T & { id: string }` at a bare parameter.
#[test]
fn members_may_be_generic() -> TestResult {
    verified_with(
        "record_intersection_generic",
        &[],
        &[
            "fn show<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static>(t: &SmeltRecord",
        ],
    )
}

/// Intersections that reach themselves through their own properties, through a
/// member's and through each other's.
#[test]
fn an_intersection_may_reach_itself() -> TestResult {
    verified_with(
        "record_intersection_recursive",
        &[],
        &["fn total(x: &SmeltRecord", "fn weigh(t: SmeltUnion"],
    )
}

/// The members come from modules that are read after the alias is.
#[test]
fn members_may_come_from_other_modules() -> TestResult {
    verified_with(
        "record_intersection_modules",
        &["types.ts", "more.ts", "use.ts"],
        &["fn poke(x: &SmeltRecord", "fn total(x: &SmeltRecord"],
    )
}
