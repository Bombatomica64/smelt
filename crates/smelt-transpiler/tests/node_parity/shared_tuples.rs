//! Tuples the program writes, compares by identity or changes as arrays, which
//! are the JavaScript arrays they are and not values.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// A write through one name of a tuple is read through every other one: an
/// element, a compound assignment, a pattern, a callee, a class field, an
/// `any`; and the element is read out before anything else runs, so a callee
/// or a callback may write the same tuple.
///
/// Type preservation: the tuple is a list of its element type, not erased.
#[test]
fn writes_reach_every_name() -> TestResult {
    let program = verified_program("shared_tuple_writes", &[])?;
    ensure(
        program.contains("SmeltList<f64>) -> SmeltList<f64>"),
        "a shared `[number, number]` is a list of numbers",
    )?;
    verify_node_parity("shared_tuple_asserted")?;
    verify_node_parity("shared_tuple_borrows")?;
    verify_node_parity("shared_tuple_signatures")?;
    verify_node_parity("shared_tuple_containers")
}

/// `===`, `switch`, `indexOf`, `Map`, `Set`, `WeakMap`, `WeakSet` and a type
/// parameter tell two equal tuples apart and one tuple under two names not.
#[test]
fn a_tuple_is_itself() -> TestResult {
    verify_node_parity("shared_tuple_identity")?;
    verify_node_parity("shared_tuple_triggers")
}

/// `const xs: number[] = pair` is the tuple itself, for a variable, a parameter,
/// a `readonly` view, a union list and an `any[]`; before, the write was lost.
#[test]
fn a_tuple_seen_as_a_list_is_one_array() -> TestResult {
    verify_node_parity("shared_tuple_views")?;
    // Hono's `StringBuffer`: each callee appends to `buffer[0]`.
    verify_node_parity("shared_tuple_buffers")
}

/// `push`, `pop`, `splice`, `length = n`, `sort` and a value of another type: a
/// position answers for what it holds where any value goes, and throws a
/// `TypeError` that can be caught where its type is needed.
#[test]
fn a_tuple_changed_as_an_array() -> TestResult {
    for name in [
        "shared_tuple_lengths",
        "shared_tuple_shortened",
        "shared_tuple_other_values",
        "shared_tuple_elements",
        "shared_tuple_missing",
    ] {
        verify_node_parity(name)?;
    }
    Ok(())
}

/// JSON, a log, a template, spreads, patterns, `Map`, `Object.fromEntries`,
/// `apply`, generators, promises and unions of tuples take a shared tuple as
/// they take any other.
#[test]
fn a_shared_tuple_is_read_as_any_other() -> TestResult {
    for name in [
        "shared_tuple_text",
        "shared_tuple_consumers",
        "shared_tuple_patterns",
        "shared_tuple_unions",
        "shared_tuple_entries",
        "shared_tuple_absences",
    ] {
        verify_node_parity(name)?;
    }
    Ok(())
}

/// A literal takes the type of its place wherever one is written: the arguments
/// of `new Set`, `new Map` and of a generic class, calls, `return`, defaults,
/// spreads, the arms of `?:` and `??`, and other literals. `["s", 9]` in a
/// `new Set<[string, number]>` used to hold the text `"9"`.
#[test]
fn a_literal_of_a_shared_tuple_keeps_its_types() -> TestResult {
    verify_node_parity("shared_tuple_literals")
}

/// The patterns of assignments and loops take apart what they are given, not the
/// literal they are spelled as: `[n = 3] = [null]` leaves `null`.
#[test]
fn an_assignment_takes_a_shared_tuple_apart() -> TestResult {
    verify_node_parity("shared_tuple_assignments")
}

/// Two places of a tuple whose types look alike at run time (`number[]` and
/// `string[]`, a list and a pair, two records of which one has a property more),
/// filled from a value of unknown type: each is read as its place says and stays
/// the object it is, and an identity test sees the value itself.
///
/// Type preservation, on the same source: each list type stays an arm, so no
/// `number[]` becomes a list of numbers and texts.
#[test]
fn a_place_of_a_shared_tuple_has_its_own_type() -> TestResult {
    let program = verified_program("shared_tuple_positions", &[])?;
    let arms = "    M0(SmeltList<f64>),\n    M1(SmeltList<JsString>),\n";
    ensure(
        program.contains(arms),
        "`[number[], string[]]` does not keep its two list types",
    )
}

/// A tuple holding the record that holds it.
#[test]
fn a_tuple_in_a_cycle() -> TestResult {
    verify_node_parity("shared_tuple_cycles")
}

/// Type preservation: the entries a loop takes apart stay `(JsString, f64)`
/// although the program writes another `[string, number]`.
#[test]
fn entries_taken_apart_stay_values() -> TestResult {
    let program = verified_program("shared_tuple_loops", &[])?;
    ensure(
        program.contains("let mut __smelt_for_item: (JsString, f64);"),
        "the loop runs over plain pairs",
    )
}

/// Behaviour, against Node: a tuple one position of which takes any value is
/// the array it is once the program counts, changes or compares it.
/// `f(undefined)` has one argument, and `args.pop()` takes the last one.
#[test]
fn tuples_with_a_position_of_any_type() -> TestResult {
    verify_node_parity("tuples_with_a_position_of_any_type")
}

/// A type that grows through several members has too many instances to compare them all:
/// the program compiles in a second, where it took a minute, and its tuples are shared.
#[test]
fn growing_alias() -> TestResult {
    verify_node_parity("growing_alias")
}
