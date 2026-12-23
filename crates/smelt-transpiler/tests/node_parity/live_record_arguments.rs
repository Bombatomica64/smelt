//! A record handed to a parameter of another record type is the same object.

use crate::common::{TestResult, ensure};
use crate::{build_fixture, run_in_zone, verified_program, verify_node_parity};

/// Rule: a record parameter `o: { v?: T }` or `Slot<T>` takes the caller's own
/// object, whatever record type the caller declares it at.
///
/// Behaviour, against Node: a write on either side is read on the other, for a
/// literal type, a named interface, a nested property and a class instance;
/// before, the callee wrote a copy. Type preservation: a call that can see its
/// argument as `Slot<f64>` keeps the function's `T`.
#[test]
fn a_record_argument_is_the_callers_object() -> TestResult {
    let program = verified_program("live_record_arguments", &[])?;
    for name in ["write", "named", "set"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` keeps its type parameter"),
        )?;
    }
    Ok(())
}

/// `===`, `indexOf`, `Set` and `Map` find one object through every view of it,
/// and JSON, inspection and spread read the object rather than the view.
#[test]
fn a_viewed_record_keeps_its_identity() -> TestResult {
    verify_node_parity("live_record_identity")
}

/// Missing, `undefined` and `null` stay apart on both sides of a view.
#[test]
fn a_viewed_property_keeps_its_presence() -> TestResult {
    verify_node_parity("live_record_presence")
}

/// A value stored through a wider view is read back through it and by every
/// whole-object read, although the record's own field cannot hold it; an
/// assignment at the record's own type replaces it.
#[test]
fn a_wider_view_may_store_a_value_of_another_type() -> TestResult {
    let program = verified_program("values_beside_a_property", &[])?;
    ensure(
        program.contains("struct NumInner {\n    v: f64,"),
        "the record's own property keeps its type",
    )
}

/// The one place this differs from Node: a read at the property's own type
/// throws a catchable `TypeError`, where JavaScript hands the string on as the
/// `number` the type says it is.
#[test]
fn a_typed_read_of_another_value_throws() -> TestResult {
    let name = "typed_read_of_another_value";
    let (_, project) = build_fixture(name, &[])?;
    let message = "true property 'v' holds a string, which its declared type does not allow";
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!("s\n{message}\n3 2\n{message}\n4\n"),
    )
}
