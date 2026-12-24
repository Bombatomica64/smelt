//! One array seen at two typed element types.

use crate::common::{TestResult, ensure};
use crate::{build_fixture, run_in_zone, verified_program};

/// Behaviour, against Node: `Dog[]` as `Animal[]`, `number[]` as
/// `(number | null)[]`, `{ a; b? }[]` as `{ a }[]` and nested lists stay one
/// array: every kind of write through either name, a callee, a closure, a field,
/// a callee that throws half way, a write to one view while the other is walked.
/// Type preservation, on the same source: nothing is erased for it.
#[test]
fn shared_typed_lists() -> TestResult {
    let program = verified_program("shared_typed_lists", &[])?;
    for expected in [
        "smelt_list_link::<Dog, Animal>",
        "smelt_list_link::<f64, Option<f64>>",
        "smelt_list_link::<Wide, Named>",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("SmeltList<SmeltUnknown> ="),
        format!("a typed list is held erased:\n{program}"),
    )
}

/// Behaviour, against Node: three views of one array of which the middle one is
/// the narrowest, written from each end; writes through a view another value
/// left behind; a list read out of an erased value and written; a generic
/// class's `(T | number)[]` field; an erased callee that grows a `string[]`.
#[test]
fn shared_list_views() -> TestResult {
    let program = verified_program("shared_list_views", &[])?;
    for expected in [
        "fn names(xs: &SmeltList<Animal>)",
        "let mut tags: SmeltList<JsString>",
        "smelt_list_narrowed(",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// A documented Smelt divergence, not Node parity: TypeScript lets an `Animal`
/// into a `Dog[]` through `Animal[]`, and Node reads it back as a `Dog` with a
/// property missing; a record with a fraction gets into a list of `int32`s so too. Smelt's list of `Dog`s has no such value to give, so the
/// read that meets it throws the `TypeError` an erased foreign value does
/// (`erased_generic_list_foreign_value_throws`), inside a `try` as well. The
/// length and every other element are as in Node, and what `pop` took out has
/// left the list.
#[test]
fn shared_list_foreign_reads() -> TestResult {
    let (_, project) = build_fixture("shared_list_foreign_reads", &[])?;
    let animal = "true Smelt list cast: expected Dog, got Animal";
    run_in_zone(
        &project,
        "shared_list_foreign_reads",
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!(
            "length 2\n\
             other element a\n\
             element {animal}\n\
             walk {animal}\n\
             pop {animal}\n\
             interface true Smelt list cast: expected Wide, got Named\n\
             closure {animal}\n\
             narrower number true Smelt list cast: expected Cursor, got Loose\n\
             drain b,caught,a\n"
        ),
    )
}

/// Behaviour, against Node: two record types that differ in how a field stores
/// its number are one array when a list of the first is seen as a list of the
/// second, whichever write is made, through whichever name.
#[test]
fn shared_list_of_wider_records() -> TestResult {
    let program = verified_program("shared_list_of_wider_records", &[])?;
    ensure(
        program.contains("smelt_list_link::<Cursor, Loose>"),
        format!("the two lists are not linked:\n{program}"),
    )
}

/// Behaviour, against Node: an erased list read as a typed one is the same
/// array when the typed list it was made of is gone: held by a local, a record
/// field, a module constant, a `Map`, nested, and read twice.
#[test]
fn erased_list_outlives_typed() -> TestResult {
    verified_program("erased_list_outlives_typed", &[])?;
    Ok(())
}
