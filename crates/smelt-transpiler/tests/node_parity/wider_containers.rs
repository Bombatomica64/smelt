//! A container, or an object holding one, seen at wider types than it was built with.

use crate::common::{TestResult, ensure, generated_fn, generated_method};
use crate::{verified_program, verify_decided_difference};

/// Behaviour, against Node: a `Map<string, number>` at a `Map<string, unknown>` slot is
/// the same `Map`, and so is a `Set`, through a parameter and through `any`. Each was a
/// copy, so a write through either handle was lost to the other.
///
/// Type preservation, on the same source: the narrow handle keeps its typed entries.
#[test]
fn a_container_is_one_at_both_types() -> TestResult {
    let program = verified_program("container_seen_at_a_wider_type", &[])?;
    ensure(
        program.contains("SmeltJsMap<JsString, f64> = SMELT_GLOBAL_NARROW_0"),
        format!("`narrow` is a `Map<string, number>`:\n{program}"),
    )
}

/// Behaviour, against Node: a dictionary of functions that nothing sees untyped, beside a
/// `Map` and a list of functions that are. It did not compile: its erased form asked for a
/// live view this program has of the other two only.
#[test]
fn a_dictionary_of_functions_needs_no_view_of_its_own() -> TestResult {
    verified_program("dictionary_of_functions_never_seen_wider", &[]).map(drop)
}

/// Behaviour, against Node: a `Cell<number>` seen as `Cell<unknown>` is the same object
/// when a list or a `Map` of the parameter is among its properties. It was a copy.
#[test]
fn an_interface_view_shares_its_containers() -> TestResult {
    verified_program("interface_seen_at_wider_arguments", &[]).map(drop)
}

/// Behaviour, against Node: a value the narrow type does not hold, stored through the
/// wider view, leaves the other entries, the size and every later write as they are.
/// Each program reads only those at the narrow type, so none may stop at the value.
#[test]
fn a_foreign_value_leaves_the_others_as_they_are() -> TestResult {
    verified_program("values_beside_a_foreign_one", &[]).map(drop)
}

/// Behaviour, against Node: a copy, a walk, a clone and a print of a collection with such
/// an entry keep it, and hand it as it is to whatever takes any value.
#[test]
fn a_copy_and_a_walk_keep_a_foreign_entry() -> TestResult {
    verified_program("collection_with_a_foreign_entry", &[]).map(drop)
}

/// The decided difference: `get` of an entry the declared type does not hold is a
/// `TypeError`, and only there. A walk that uses the entry at that type, and an item of
/// a list, still read its conversion, a known gap: an entry a loop does not look at must
/// not stop it.
#[test]
fn a_foreign_entry_throws_where_it_is_read() -> TestResult {
    verify_decided_difference("foreign_entry_read_at_the_narrow_type")
}

/// The decided difference, where no call is between the read and the handler: each such
/// read, of an entry of a `Map` and of a value behind a cast, throws into the `catch` of
/// the `try` it is written in. The program reaches its end.
#[test]
fn a_foreign_value_read_directly_in_a_try_is_caught() -> TestResult {
    verify_decided_difference("foreign_reads_directly_in_a_try")
}

/// Behaviour, against Node: a lookup that only looks at the value answers as Node's by
/// each name of a `Map`, before and after a value of the wide type is stored by the wide
/// name, by one of no type, or in a part of an object. Such a value moves the entries out
/// of the narrow name's own store, where the value is otherwise read in place. One name
/// is also written while the value found by the other is still used.
///
/// On the same source: the narrow name still reads the value where it is.
#[test]
fn a_value_is_found_by_either_name() -> TestResult {
    let program = verified_program("map_value_read_by_a_wider_name", &[])?;
    let body = generated_fn(&program, "by_narrow")?;
    ensure(
        body.contains(".get_ref("),
        format!("`byNarrow` copies the value:\n{body}"),
    )
}

/// Behaviour, against Node: one entry its declared type does not hold, of a `Map` and of a
/// dictionary, is read as it is where the use takes any value or has an arm for it:
/// printing, `typeof`, `===`, a test of its truth, `??`, a text, a `switch`, a wider slot.
/// Each such read threw.
///
/// On the same source: a `Map` without one compares the number it holds.
#[test]
fn a_foreign_entry_only_looked_at_is_read_as_it_is() -> TestResult {
    let program = verified_program("foreign_entry_only_looked_at", &[])?;
    let body = generated_fn(&program, "is_one")?;
    ensure(
        body.contains(".holds_elsewhere()") && body.contains("== Some(1.0)"),
        format!("`isOne` has no comparison of two numbers:\n{body}"),
    )
}

/// Behaviour, against Node: an operator on a number that the object holds as a text
/// converts the text, and `+` joins it, for a property, an entry of a dictionary and one
/// of a `Map`. Each such read threw, or gave `NaN`.
///
/// On the same source: a sum that goes back into the container adds two numbers.
#[test]
fn arithmetic_converts_a_value_of_another_type() -> TestResult {
    let program = verified_program("arithmetic_on_a_value_of_another_type", &[])?;
    let body = generated_fn(&program, "count")?;
    ensure(
        body.matches(" + 1.0").count() == 2,
        format!("`count` adds something else than numbers:\n{body}"),
    )
}

/// A cast that can throw has an edge of its own inside a `try`, and sees the object all
/// the same.
#[test]
fn an_object_is_a_dictionary_in_a_try() -> TestResult {
    verified_program("object_as_a_dictionary_in_a_try", &[]).map(drop)
}

/// A table that nothing writes to has no entry of another type, and no method that looks
/// for one.
#[test]
fn a_constant_table_beside_a_foreign_entry() -> TestResult {
    let program = verified_program("constant_table_beside_a_foreign_entry", &[])?;
    for table in ["name_of", "size_of"] {
        let body = generated_fn(&program, table)?;
        ensure(
            !body.contains("SmeltUnknown") && !body.contains("elsewhere"),
            format!("`{table}` looks for another type in a constant table:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: each way a dictionary comes to hold an entry of another type.
///
/// On the same source: a record seen as a dictionary of texts, and printed without its
/// type, holds texts only, so its reader has no second branch. It had one as soon as any
/// object of the program lost its type. A new empty object without one puts nothing in a
/// dictionary either, unless it has another name.
#[test]
fn only_a_dictionary_that_something_else_is_put_in_looks_for_it() -> TestResult {
    let program = verified_program("dictionary_beside_one_with_a_foreign_entry", &[])?;
    let looks = |name| {
        let is_method = matches!(name, "leads" | "shows");
        let find = if is_method {
            generated_method
        } else {
            generated_fn
        };
        find(&program, name).map(|body| body.contains("elsewhere"))
    };
    for name in ["join", "leads"] {
        ensure(
            !looks(name)?,
            format!("`{name}` looks for a value of another type:\n{program}"),
        )?;
    }
    for name in [
        "written", "untyped", "hidden", "cast", "added", "shows", "through", "other",
    ] {
        ensure(
            looks(name)?,
            format!("`{name}` looks for no value of another type:\n{program}"),
        )?;
    }
    Ok(())
}
