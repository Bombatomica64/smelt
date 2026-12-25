//! An array read from an erased object at an element type is the same array.

use crate::common::TestResult;
use crate::verify_node_parity;

/// Behaviour, against Node: `const l: number[] = o.xs` names the array `o.xs`
/// is. Every write (`push`, `pop`, `shift`, `unshift`, `splice`, an index, a
/// `length`, `sort`, `reverse`) reaches the other side, from either one, for an
/// array from a literal, `JSON.parse`, a field, an element, a `Map` value, a
/// captured variable or a callback argument, also after the field is replaced,
/// and for the arrays inside it.
#[test]
fn an_array_read_from_an_erased_object_is_the_same_array() -> TestResult {
    verify_node_parity("erased_array_is_the_same_array")
}

/// Behaviour, against Node: the same for elements of every kind. An element
/// that is not of the asserted type stays what it is until typed code writes
/// its place, an object stays itself wherever `sort` or `splice` moves it, and an array
/// typed code created as `number[]` holds a `null` written through a
/// `(number | null)[]`.
#[test]
fn an_erased_array_keeps_elements_of_every_kind() -> TestResult {
    verify_node_parity("erased_array_elements")
}

/// Behaviour, against Node: an object of an erased array is that object after
/// typed code reverses, sorts, pops, pushes, splices or swaps the list, also
/// where another object of the same content is beside it, for a record that is
/// written through and for one that is not.
#[test]
fn records_of_an_erased_array_stay_themselves() -> TestResult {
    verify_node_parity("erased_array_records")
}

/// Behaviour, against Node: a list converted for one operation shows a write
/// made between the conversion and the operation, by the operand, a function or
/// an earlier turn of a loop, in the arrays inside it too.
#[test]
fn a_list_read_once_shows_the_writes_before_the_read() -> TestResult {
    verify_node_parity("erased_array_compared")
}

/// A tuple that is written is a list, each element at the type of its place: read
/// from an untyped array it is that array too.
#[test]
fn a_tuple_of_an_erased_array_is_the_same_array() -> TestResult {
    verify_node_parity("erased_array_tuples")
}
