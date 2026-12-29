//! `delete list[index]` empties one slot of a list.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: the slot reads as `undefined` under every name of
/// the list, the length stays, and an index the list does not have changes
/// nothing. For a list of numbers, of a union, of `unknown`, in a field, behind
/// a parameter or a type parameter, with the text key of `for..in`, and for a
/// tuple seen as a list. The element used to stay.
///
/// Type preservation, on the same source: the list keeps its element type.
#[test]
fn deleted_list_slots() -> TestResult {
    let program = verified_program("deleted_list_slots", &[])?;
    ensure(
        program.contains("SmeltList<f64>")
            && !program.contains("fn drop(list: SmeltUnknown")
            && !program.contains("fn drop(list: &SmeltUnknown"),
        "a list with a deleted slot is still a list of numbers",
    )
}
