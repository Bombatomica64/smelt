//! `d.keys()`, `d.values()` and `d.items()` that a program keeps.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a held view shows the dictionary as it is when asked,
/// in `len`, `in`, a loop, a set operator, a comparison and its text, of a `dict` and
/// of the mappings of `collections`; a loop over one raises when the size changes.
///
/// Type preservation: a parameter says what the view shows.
#[test]
fn a_held_view_is_live() -> TestResult {
    let program = verified_program("dict_views_held")?;
    ensure(
        program.contains("SmeltPyView<String>")
            && program.contains("SmeltPyView<(String, SmeltPyInt)>"),
        "a view lost the type of what it shows",
    )
}

/// Behaviour, against `CPython`: a view of the module, one held as `Any` or by a type
/// parameter, which stays the same object, and an optional one.
#[test]
fn a_view_without_a_static_type_is_the_same_view() -> TestResult {
    verified_program("dict_views_untyped").map(drop)
}

/// Behaviour, against `CPython`: a view that is read where it is written, copied, spread,
/// unpacked, or given to a function of any iterable.
#[test]
fn a_view_is_read_as_any_iterable() -> TestResult {
    verified_program("dict_views_read").map(drop)
}

/// Behaviour, against `CPython`: views in fields, results, optionals, unions, generic
/// functions and closures, by their annotations.
#[test]
fn annotated_views() -> TestResult {
    verified_program("dict_views_typed").map(drop)
}

/// Behaviour, against `CPython`: views of dictionaries by floats, booleans, tuples and
/// `None`, and of the empty one.
#[test]
fn views_of_other_keys() -> TestResult {
    verified_program("dict_views_keys").map(drop)
}

/// Behaviour, against `CPython`: `==`, `is`, the orders and the set operators of views,
/// beside sets, lists, tuples, texts and dictionaries, and views as text.
#[test]
fn views_combined_with_other_iterables() -> TestResult {
    verified_program("dict_views_combined").map(drop)
}

/// Behaviour, against `CPython`: `[*items]` and `{*items}` are a new list and a new
/// set, whatever collection the items come from.
#[test]
fn spread_views_and_tuples() -> TestResult {
    verified_program("dict_views_spread").map(drop)
}
