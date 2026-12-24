//! A type alias that refers to itself and declares its object types in place.
//!
//! Type preservation, for every fixture: the alias is ONE union, whose own
//! fields hold that union again. No level is unfolded, and no value of it goes
//! through the erased carrier.

use std::collections::BTreeSet;

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The types the arms of each union enum of `program` hold.
fn union_arms(program: &str) -> Vec<BTreeSet<&str>> {
    let mut unions = Vec::new();
    let mut lines = program.lines();
    while let Some(line) = lines.next() {
        if line.starts_with("pub enum SmeltUnion") {
            unions.push(
                lines
                    .by_ref()
                    .take_while(|arm| *arm != "}")
                    .filter_map(|arm| arm.split_once('(').map(|(_, held)| held))
                    .collect(),
            );
        }
    }
    unions
}

/// Checks that `program` declares `count` unions and no dictionary of erased
/// values.
///
/// A check that rules an arm out leaves a union of the others; it is part of
/// the declared one, so it is not counted.
fn ensure_unions(program: &str, count: usize) -> TestResult {
    let unions = union_arms(program);
    let declared = unions
        .iter()
        .filter(|arms| {
            !unions
                .iter()
                .any(|other| other.len() > arms.len() && other.is_superset(arms))
        })
        .count();
    ensure(
        declared == count,
        format!("expected {count} unions, found {declared} in {unions:?}:\n{program}"),
    )?;
    ensure(
        !program.contains("SmeltDict<JsString, SmeltUnknown>"),
        format!("an object literal became a dictionary of erased values:\n{program}"),
    )
}

/// Behaviour, against Node: reads, writes and identity through a parameter, a
/// result, a list, a map, an optional property, a tuple, and two aliases that
/// refer to each other.
///
/// Type preservation: one union per alias (`E`, `P` and `Q`).
#[test]
fn an_alias_is_one_type_wherever_it_stands() -> TestResult {
    ensure_unions(&verified_program("recursive_alias_positions", &[])?, 3)
}

/// Behaviour, against Node: two instantiations of one alias, and one with a
/// property the arms do not share.
///
/// Type preservation: `E<number>` and `E<string>` are one generic enum at two
/// arguments, as the declaration is one.
#[test]
fn two_instantiations_share_the_generic_declaration() -> TestResult {
    ensure_unions(&verified_program("recursive_alias_generic", &[])?, 2)
}

/// Behaviour, against Node: a write through one and through two arms of
/// `T | { l: R<T>; r: R<T> }` lands in the object that was put there.
///
/// Type preservation: `R<number>` and `R<string>` are one generic enum and `Nest`
/// is another, and the fields hold them.
#[test]
fn a_write_through_an_arm_reaches_the_object() -> TestResult {
    let program = verified_program("recursive_alias_writes", &[])?;
    ensure_unions(&program, 2)?;
    ensure(
        ["l", "o"].iter().all(|field| {
            program.contains(&format!("\n    {field}: SmeltUnion"))
                && !program.contains(&format!("\n    {field}: SmeltUnknown"))
        }),
        format!("an arm's field is stored erased:\n{program}"),
    )
}

/// Behaviour, against Node: `Extract`, `Exclude`, an indexed access, `Partial`,
/// a literal passed without an annotation, and a round trip through `unknown`.
#[test]
fn a_derived_type_names_the_declared_arms() -> TestResult {
    verified_program("recursive_alias_derived", &[]).map(drop)
}

/// Behaviour, against Node: an alias imported directly, through a re-export
/// under another name, and through an alias of the alias.
///
/// Type preservation: one declaration is one union, whatever names reach it.
#[test]
fn an_imported_alias_is_the_declared_type() -> TestResult {
    let program = verified_program("recursive_alias_modules", &["shapes.ts", "index.ts"])?;
    ensure_unions(&program, 1)
}

/// Behaviour, against Node: an alias whose inner occurrence has other
/// arguments, `N<X[]>` inside `N<X>`, has no finite expansion. It terminates
/// and runs.
#[test]
fn a_non_regular_alias_terminates() -> TestResult {
    verified_program("recursive_alias_non_regular", &[]).map(drop)
}

/// Behaviour, against Node: a type parameter that is an arm by itself or the
/// value of a dictionary arm, in a recursive alias and in the fields of a
/// generic record.
///
/// Such a union has no enum of its own, so the record stores it erased at every
/// instantiation, and each write and read of the field agrees on that.
#[test]
fn a_type_parameter_may_be_an_arm() -> TestResult {
    verified_program("recursive_alias_parameter_arm", &[]).map(drop)
}

/// Behaviour, against Node: a property path narrowed to some arms of a union
/// written in place is read as those arms, generic aliases included, and what
/// is written through the value read reaches the object that holds it.
#[test]
fn a_narrowed_property_path_is_the_arm() -> TestResult {
    let generated = verified_program("recursive_alias_paths", &[])?;
    ensure(
        !generated.contains("smelt_index_assign(&mut smelt_erased"),
        format!("a write through a narrowed path went through an erased copy:\n{generated}"),
    )
}

/// Behaviour, against Node: an instance of a generic union at `never` goes
/// wherever another instance is expected, and stays the same object.
///
/// Type preservation: the arm that requires a `never` is left out, so the
/// instance is the record of the other arm.
#[test]
fn an_arm_without_a_value_is_left_out() -> TestResult {
    let generated = verified_program("union_arm_without_a_value", &[])?;
    ensure(
        generated.contains("SMELT_GLOBAL_NONE_0: ::std::cell::RefCell<SmeltRecord"),
        format!("`State<never>` is not the record of its one arm:\n{generated}"),
    )
}

/// Behaviour, against Node: a value of the arm that was left out, arriving
/// through a cast, `any` or `JSON.parse`, stays whole or throws a `TypeError`;
/// it never loses its property without an error.
///
/// Type preservation: the surviving arm's `undefined` stays a unit field, and
/// what arrives there is kept beside the record.
#[test]
fn a_value_of_a_left_out_arm_is_never_cut() -> TestResult {
    let generated = verified_program("union_arm_without_a_value_arrives", &[])?;
    ensure(
        generated.contains("&[(\"value\", false, true)])"),
        format!("a value where the type says `undefined` is not kept:\n{generated}"),
    )
}

/// Behaviour, against Node: reads of the arm that was left out compile, a union
/// may keep no arm or one that is a union, and a generic call at `never`
/// answers one object.
#[test]
fn a_union_without_an_arm_keeps_its_uses() -> TestResult {
    verified_program("union_arms_without_a_value_forms", &[]).map(drop)
}
