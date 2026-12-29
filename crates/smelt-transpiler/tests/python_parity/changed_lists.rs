//! Callbacks, keys and conversions that change the list they are called over.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: a loop body, a comprehension, a callback of
/// `map`, `filter`, `reduce`, `max`, `min`, `any` and `sorted`, or an object's
/// own `__str__` that changes the list being read. The iterators, `enumerate`
/// and `zip` among them, go on while the list has an item at the next index;
/// `list.sort` shows its key an empty list and raises when the key changed it.
#[test]
fn callbacks_change_their_list() -> TestResult {
    verified_program("callbacks_change_their_list").map(drop)
}

/// Behaviour, against `CPython`: a nested function that rebinds (`nonlocal`) or
/// changes a variable of the function that calls it with that variable. The
/// argument is the value from before the call.
#[test]
fn callbacks_change_captured_variables() -> TestResult {
    verified_program("callbacks_change_captured_variables").map(drop)
}

/// Behaviour, against `CPython`: `print`, `str`, `repr`, an f-string,
/// `json.dumps` and an exception argument of a container that the function takes
/// and changes (`items.append(1)`, then `f"{items}"`) did not compile.
///
/// Rule: a `&mut` of a value has the text of the value.
#[test]
fn text_of_changed_parameters() -> TestResult {
    verified_program("text_of_changed_parameters").map(drop)
}

/// Behaviour, against `CPython`: `self`, and a container that the function takes
/// and changes, beside `==`, `!=`, `<` and `in`, on either side.
///
/// Rule: a comparison is one of the values, whatever refers to them.
#[test]
fn compared_references() -> TestResult {
    verified_program("compared_references").map(drop)
}

/// Behaviour, against `CPython`: a comparison that raises ends a sort with the
/// items in the order they had reached, in short lists, long ones and in the
/// middle of a merge; the list is empty while it is sorted, and one that got
/// items by then raises `ValueError`.
#[test]
fn sorts_that_raise() -> TestResult {
    verified_program("sorts_that_raise")?;
    verified_program("sorts_that_raise_in_place").map(drop)
}

/// Behaviour, against `CPython`: a store to an item a list does not have raises
/// `IndexError` and changes nothing, after the value and the index are
/// evaluated: in every place that holds the list, `+=`, an unpacking and a
/// `for` target included. It used to fill the list with zeros up to the item,
/// as JavaScript fills an array, and to stop the program below the first one.
#[test]
fn list_stores_out_of_range() -> TestResult {
    verified_program("list_stores_out_of_range").map(drop)
}
