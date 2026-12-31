//! What an operation does with the items of a generic container.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// The functions whose operations only store, move, remove or order items.
const TYPED: &[&str] = &[
    "changes_a_set",
    "empties_a_set",
    "grows_a_list",
    "moves_in_a_list",
    "writes_in_a_list",
    "empties_a_list",
    "freezes_a_list",
    "changes_a_map",
    "empties_a_map",
    "changes_a_record",
    "seals_a_record",
    "sorts_by",
    "folds_a_list",
    "awaits_all",
];

/// The functions that keep a list of the parameter where any value goes: it is
/// linked there to the caller's.
const LINKED: &[&str] = &["keeps_rows", "keeps_in_front", "keeps_by_default"];

/// The function that reads an item.
const ERASED: &[&str] = &["joins_a_list"];

/// Behaviour, against Node: sets, maps, records and lists of a type parameter
/// are changed in place, and what is stored in one is the caller's own object.
///
/// Types: an operation that asks nothing of an item leaves the parameter a
/// Rust generic, and so does one that keeps a list of them as `unknown[]`; one
/// that reads an item does not.
#[test]
fn operations_that_only_move_items() -> TestResult {
    let program = verified_program("operations_that_only_move_items", &[])?;
    for name in TYPED {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with("<T: ") || body.starts_with("<V: "),
            format!("`{name}` lost its type parameter:\n{body}"),
        )?;
        ensure(
            !body.contains("SmeltUnknown::"),
            format!("`{name}` erases an item:\n{body}"),
        )?;
    }
    for name in LINKED {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with("<T: ") && body.contains("into_linked_unknown_list"),
            format!("`{name}` does not keep the caller's own list:\n{body}"),
        )?;
    }
    for name in ERASED {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with('('),
            format!("`{name}` cannot answer for an opaque item:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a sort of a type parameter's items puts each
/// `undefined` last and never asks its comparator about one, whether the items
/// come by a call, by a function held as a value, or by a method.
#[test]
fn sorts_of_missing_items() -> TestResult {
    verified_program("sorts_missing_items", &[])?;
    verified_program("sorts_missing_items_in_methods", &[])?;
    Ok(())
}

/// The functions of [`generic_containers_keep_identity`] and what shows that
/// each hands on the caller's own container.
const KEEPS_IDENTITY: &[(&str, &str)] = &[
    ("hold", "into_live_smelt_unknown"),
    ("hold_set", "into_live_smelt_unknown"),
    ("hold_map", "into_live_smelt_unknown"),
    ("keeps_row", "into_linked_unknown_list"),
    ("keeps_rows", "into_linked_unknown_list"),
    ("as_unknowns", "into_linked_unknown_list"),
    ("through", "into_linked_unknown_list"),
    ("nested", "into_live_smelt_unknown"),
    ("takes", "smelt_typed_array_list"),
    ("reads", "smelt_untyped_linked_list"),
    ("reads_rows", "smelt_untyped_linked_list"),
    ("flat_map_each", "into_linked_unknown_list"),
    ("zip_with_all", "into_live_smelt_unknown"),
];

/// Behaviour, against Node: a list, set or map of a type parameter that is kept
/// where any value goes, or read from there, is the caller's own object. A
/// write on either side is seen on the other.
///
/// Types: each function keeps its type parameter all the same.
#[test]
fn generic_containers_keep_identity() -> TestResult {
    let program = verified_program("generic_containers_keep_identity", &[])?;
    for (name, link) in KEEPS_IDENTITY {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with('<') && body.contains(link),
            format!("`{name}` copies the container or lost its type parameter:\n{body}"),
        )?;
    }
    ensure(
        generated_fn(&program, "fill_with")?.starts_with('<'),
        "`fill_with` lost its type parameters",
    )
}

/// Behaviour, against Node: an instance that holds its class's parameter as
/// `unknown` has the caller's own list, whether it comes in through a field, a
/// literal or a constructor. The constructors did not compile before.
#[test]
fn containers_in_erased_instances() -> TestResult {
    let program = verified_program("containers_in_erased_instances", &[])?;
    for name in ["put", "make", "crate_", "stash", "plain"] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.contains("into_linked_unknown_list"),
            format!("`{name}` copies the list:\n{body}"),
        )?;
    }
    Ok(())
}
