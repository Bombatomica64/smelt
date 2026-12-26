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

/// The functions that read an item, or keep a list of the parameter where any
/// value goes: a copy there would be another list.
const ERASED: &[&str] = &[
    "joins_a_list",
    "keeps_rows",
    "keeps_in_front",
    "keeps_by_default",
];

/// Behaviour, against Node: sets, maps, records and lists of a type parameter
/// are changed in place, and what is stored in one is the caller's own object.
///
/// Types: an operation that asks nothing of an item leaves the parameter a
/// Rust generic; one that reads an item, or would copy a list, does not.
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
    for name in ERASED {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with('('),
            format!("`{name}` cannot answer for an opaque item:\n{body}"),
        )?;
    }
    Ok(())
}
