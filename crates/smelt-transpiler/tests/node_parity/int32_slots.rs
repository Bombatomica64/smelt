//! `int32` from `"bun"`: slots that hold only proven values.

use crate::common::{TestResult, ensure, some_record_stores};
use crate::{build_fixture, run_in_zone, verified_program, verify_node_parity};

/// Behaviour, against Node: every kind of store into an int32 slot (a default
/// parameter, a property of a literal inside a list, a map or a conditional, an
/// assignment inside an expression, `super(..)`, a setter, a module variable)
/// keeps the number the program stored, and every read is a `number`.
///
/// Type preservation, on the same source: the slots are `i32` fields and
/// parameters, an optional one `Option<i32>`.
#[test]
fn int32_stores() -> TestResult {
    let program = verified_program("int32_stores", &[])?;
    for expected in ["column: i32,", "line: Option<i32>,", "sides: i32,"] {
        ensure(
            some_record_stores(&program, expected),
            format!("missing `{expected}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: ordinary programs in which no operation on a list,
/// map, set, record or tuple stores a `number` into an int32 slot. Each builds
/// and keeps its fractions: what a callback returns goes into the result, a
/// copy has a number of its own, and a name of a wider type may be read.
///
/// Type preservation: the element stays an `i32` field.
#[test]
fn int32_containers() -> TestResult {
    let program = verified_program("int32_containers", &[])?;
    ensure(
        some_record_stores(&program, "column: i32,")
            && some_record_stores(&program, "column: f64,"),
        format!("both records keep their own type:\n{program}"),
    )
}

/// Behaviour, against Node: an `int32` argument reaches the method however it
/// is called: on a subclass, through an interface, an abstract method, `super`
/// or `?.`.
///
/// Type preservation: the parameter is an `i32`.
#[test]
fn int32_calls() -> TestResult {
    let program = verified_program("int32_calls", &[])?;
    ensure(
        program.contains("to: i32") && program.contains("by: i32"),
        format!("the parameters are i32:\n{program}"),
    )
}

/// Behaviour, against Node: what the prover accepts as an argument, counters,
/// `Math.max` and records among them, keeps its value in methods and functions.
///
/// Type preservation: the parameter is an `i32`.
#[test]
fn int32_proven() -> TestResult {
    let program = verified_program("int32_proven", &[])?;
    ensure(
        program.contains("n: i32"),
        format!("the parameter is an i32:\n{program}"),
    )
}

/// Behaviour, against Node: `c ?? { column: 2.5 }` for a `c` that is
/// `undefined`, `null` or an `int32` record, alone and in a chain. The literal
/// keeps its fraction, and a write through the result reaches the record.
#[test]
fn int32_absent() -> TestResult {
    verify_node_parity("int32_absent")
}

/// Behaviour, against Node: `c ? a : b` and `a ?? b` with an int32 record on one
/// side, where the context asks for a record with a `number`. The other side may
/// be absent, a record with more members, or an `any` that holds a number.
#[test]
fn int32_arms() -> TestResult {
    verify_node_parity("int32_arms")
}

/// Behaviour, against Node: `up ? cursor : { column: 1.5 }` given to a function,
/// a constructor, a method and a list of the wider type.
#[test]
fn int32_arm_arguments() -> TestResult {
    verify_node_parity("int32_arm_arguments")
}

/// Behaviour, against Node: an `int32` prints, converts to text, compares, sorts,
/// joins, serializes and is copied as the number it is, bare and in an optional,
/// a union, a list (right-aligned in a long one), a tuple, a map, a set, a
/// record, a class and a generic of it.
#[test]
fn int32_printed() -> TestResult {
    verify_node_parity("int32_printed")
}

/// On purpose not what Node prints. After `1.5` is written through a name that
/// says `number`, a read at the `int32` type throws a catchable `TypeError`,
/// where JavaScript hands `1.5` on as the `int32` it is not. The wider name
/// reads `1.5` back, and a whole number written to either ends it. The wider
/// name is a variable, an arm of `?:` on either side, and the left of `??`.
#[test]
fn an_int32_read_of_a_fraction_throws() -> TestResult {
    let name = "int32_typed_read";
    let (_, project) = build_fixture(name, &[])?;
    let refused = |held: &str| {
        format!(
            "{held} true property 'column' holds {held}, which its declared type does not allow"
        )
    };
    let lines = [
        refused("1.5"),
        "2 2".to_owned(),
        refused("2.5"),
        refused("3.5"),
        refused("4.5"),
        "6 6".to_owned(),
    ];
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!("{}\n", lines.join("\n")),
    )
}

/// Behaviour, against Node: an `int32` read out of a value whose type says
/// less. A literal with a string beside the `int32`, `any`, `unknown`, a parsed
/// text, and a record that is one arm of a union with a text.
#[test]
fn int32_from_erased() -> TestResult {
    verify_node_parity("int32_from_erased")
}

/// On purpose not what Node prints. A value that is no `int32`, read as one out
/// of `any` or `unknown`, throws a catchable `TypeError`: a fraction is not cut
/// and `-0` does not become `0`.
#[test]
fn an_erased_value_that_is_no_int32_throws() -> TestResult {
    let name = "int32_erased_refusals";
    let (_, project) = build_fixture(name, &[])?;
    let property = |held: &str| {
        format!("true property 'column' holds {held}, which its declared type does not allow")
    };
    let lines = [
        "read 2".to_owned(),
        property("1.5"),
        property("-0"),
        property("NaN"),
        property("2147483648"),
        property("a string"),
        property("null"),
        "true expected int32, got undefined at Cursor.column".to_owned(),
        property("0.25"),
        "true expected int32, got 2.5".to_owned(),
        property("2.5"),
        "true expected int32, got 3.5".to_owned(),
        property("3.5"),
    ];
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!("{}\n", lines.join("\n")),
    )
}

/// Behaviour, against Node: a record with an `int32` rebuilt from an erased
/// value by its own conversion. The conversion left the `int32` out, so in
/// `store.push(a).push(b)` the second record arrived with `0`. A method taking an
/// `int32` could not be called on an erased receiver at all.
#[test]
fn int32_rebuilt_records() -> TestResult {
    verify_node_parity("int32_rebuilt_records")
}

/// Behaviour, against Node: `int32` as a type argument. `new Box<int32>(4)` and
/// `Map<int32, V>.get(3)` did not compile or were refused, and
/// `Map<int32, V>.delete(3.5)` removed the entry of `3`: a number that is no
/// `int32` is no key of such a map.
#[test]
fn int32_type_arguments() -> TestResult {
    let program = verified_program("int32_type_arguments", &[])?;
    for expected in ["SmeltJsMap<i32, JsString>", "Box_<i32>"] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}
