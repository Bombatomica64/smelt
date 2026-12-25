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
