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
