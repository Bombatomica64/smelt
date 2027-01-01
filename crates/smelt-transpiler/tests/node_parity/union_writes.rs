//! A write to a property of a value whose type is a union.

use crate::common::{TestResult, ensure};
use crate::{build_fixture, run_in_zone, verified_program};

/// Behaviour, against Node: the caller's object holds what was written through
/// a union, for each way to write (`=`, `+=`, `++`, a destructuring target, a
/// quoted key) and each place the union comes from (a parameter, an optional
/// one, a local alias, a field, a list item, a loop variable, a map value, a
/// closure's capture). Each case has its own two types, so that no other write
/// stores them behind a handle.
///
/// Type preservation: an arm the check ruled out is not written, so its type
/// stays a plain value.
#[test]
fn a_write_through_a_union_reaches_the_caller() -> TestResult {
    let program = verified_program("union_write_reaches_the_caller", &[])?;
    for shared in [
        "struct AAssign(::std::rc::Rc<",
        "struct BAssign(::std::rc::Rc<",
        "struct BRuled(::std::rc::Rc<",
        "struct ALeft(::std::rc::Rc<",
    ] {
        ensure(
            program.contains(shared),
            format!("expected `{shared}` in the generated program:\n{program}"),
        )?;
    }
    for ruled_out in [
        "struct ARuled(::std::rc::Rc<",
        "struct BLeft(::std::rc::Rc<",
    ] {
        ensure(
            !program.contains(ruled_out),
            format!("`{ruled_out}` is never written, so it stays a value:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `delete`, a key only the run knows, a value read
/// from the object being written, a class with a setter, and a module variable.
///
/// Type preservation: each arm writes its own typed property, never through the
/// erased carrier.
#[test]
fn each_kind_of_write_goes_to_the_arm_held() -> TestResult {
    let program = verified_program("union_write_kinds", &[])?;
    ensure(
        !program.contains("smelt_index_assign(&mut smelt_erased"),
        format!("no write rebuilds the value from an erased copy:\n{program}"),
    )
}

/// Behaviour, against Node: `=`, `+=`, a key only the run knows and `delete`
/// reach the caller's object with a dictionary held and with a record held,
/// where the union has an arm of each; a dictionary's property written after a
/// `delete` comes last. A dictionary that is a view of a record writes the
/// record.
///
/// Type preservation: the generic record stores its `T`, and no write goes
/// through the erased carrier.
#[test]
fn a_write_through_a_union_reaches_a_dictionary() -> TestResult {
    let program = verified_program("union_writes_with_a_dictionary", &[])?;
    ensure(
        program.contains("struct Box_Inner<T> {\n    v: T,"),
        format!("the record keeps its type parameter:\n{program}"),
    )?;
    ensure(
        !program.contains("smelt_index_assign(&mut smelt_erased"),
        format!("no write rebuilds the value from an erased copy:\n{program}"),
    )
}

/// A union's arm that is a view of another record writes through the view: a
/// value the record's own property cannot hold is kept beside the object, for
/// `=`, a key only the run knows and `delete`. As in
/// `live_record_arguments`, a read at the property's own type then throws a
/// `TypeError`, where Node hands the string on; every other line is Node's.
#[test]
fn a_write_through_a_union_keeps_what_a_view_keeps() -> TestResult {
    let name = "union_writes_through_a_view";
    let (_, project) = build_fixture(name, &[])?;
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        concat!(
            "2 2\n",
            "s {\"v\":\"s\",\"tag\":\"p\"}\n",
            "TypeError\n",
            "3 3\n",
            "k TypeError\n",
            "m TypeError t\n",
            "4 4\n",
            "o\n",
            "true false {\"tag\":\"q\"} TypeError\n",
            "6 {\"tag\":\"q\",\"v\":6}\n",
        ),
    )
}
