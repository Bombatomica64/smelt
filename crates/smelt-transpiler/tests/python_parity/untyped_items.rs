//! Values of no static type given to the containers of the library.
//!
//! Each is read as what it holds, and raises what `CPython` raises.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `deque`, `Counter`, `dict` and `sum` of an `Any`, with the
/// errors of one that does not fit, and `&`, `|`, `^` and `-` of its `keys()`.
#[test]
fn containers_are_made_of_an_untyped_value() -> TestResult {
    verified_program("untyped_values_in_counters_and_views")?;
    verified_program("dict_of_an_untyped_value").map(drop)
}

/// Behaviour, against `CPython`: `x in value` where the class writes no `__contains__`.
#[test]
fn an_untyped_object_is_searched_by_its_iter() -> TestResult {
    verified_program("untyped_contains_by_iter").map(drop)
}

/// Behaviour, against `CPython`: a set is looked up by a set, as the frozen one it equals.
#[test]
fn a_set_is_asked_for_an_unhashable_item() -> TestResult {
    verified_program("unhashable_item_asked_of_a_set").map(drop)
}

/// Behaviour, against `CPython`: a method's `**more` read and handed on.
#[test]
fn extra_keywords_are_a_dictionary() -> TestResult {
    verified_program("method_with_extra_keywords").map(drop)
}

/// Behaviour, against `CPython`: items read by a key, by a place, in a loop and unpacked,
/// with the errors of each, and `is None`, of values that change under the read.
///
/// Cost: a dictionary of any values is read at its own type, and `is None` makes no value.
#[test]
fn any_items_read_directly() -> TestResult {
    let program = verified_program("any_items_read_directly")?;
    ensure(
        program.contains("matches!(value, SmeltPyValue::None)"),
        "`is None` of an untyped value does more than look at it",
    )?;
    ensure(
        program.contains("row.is_none()"),
        "`is None` of an optional makes a value of it",
    )
}
