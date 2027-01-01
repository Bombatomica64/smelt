//! Operations whose operand or result is one of several types.
//!
//! `items or name` was refused on main, as were the truth and the slices of a union that
//! holds a container; `flag or 3` printed `1` for `True`.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: `or` and `and` of texts, numbers, lists, `None` and objects,
/// each operand evaluated only when it is reached; a `bool` and an `Enum` member stay so.
#[test]
fn or_answers_the_operand_it_chose() -> TestResult {
    verified_program("or_and_of_two_types")?;
    verified_program("or_keeps_bools_and_members").map(drop)
}

/// Behaviour, against `CPython`: numbers by value, containers by length, objects by what
/// their class says.
#[test]
fn a_union_is_true_by_the_member_it_holds() -> TestResult {
    verified_program("truth_of_a_union").map(drop)
}

/// Behaviour, against `CPython`: slices of a text, a list or a tuple held in a union.
#[test]
fn a_slice_is_of_the_member_held() -> TestResult {
    verified_program("slices_of_a_union").map(drop)
}

/// Behaviour, against `CPython`: a set, dict or list literal given where `int | set[int]` or
/// a union of two dictionaries is declared. On main such a dictionary did not compile.
#[test]
fn a_display_takes_its_own_member_of_the_union() -> TestResult {
    verified_program("displays_in_a_union_slot").map(drop)
}

/// A union whose arms are narrower than its place becomes the wider type arm by arm,
/// in every place that takes a value, and a `bool` in it stays that `bool`.
#[test]
fn unions_at_a_wider_type() -> TestResult {
    verified_program("unions_at_a_wider_type").map(|_| ())
}

/// A union that no arm says how to convert is asked which value it holds.
#[test]
fn unions_read_by_their_value() -> TestResult {
    verified_program("unions_read_by_their_value").map(|_| ())
}

/// A tuple fits a wider one item by item, and a test for several classes proves each of
/// them, so that both are stored at the narrower union they are declared at.
#[test]
fn values_stored_at_wider_unions() -> TestResult {
    verified_program("values_stored_at_wider_unions").map(drop)
}
