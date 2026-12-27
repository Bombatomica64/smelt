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
