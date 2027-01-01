//! An array read from an erased object at an element type is the same array.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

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

/// Behaviour, against Node: so is an array in an erased part of a value that typed code
/// reads as a list, once the whole value goes to a slot of another type: a record, a
/// `Map`, a tuple, a union of records, and what a function takes or answers.
#[test]
fn an_array_in_a_part_of_a_value_is_the_same_array() -> TestResult {
    verify_node_parity("erased_array_in_a_part")
}

/// Every operation on an array through an `any`, an `unknown` or a type parameter is
/// one on the typed list: `Object.assign`, `delete`, the methods that change it, a write
/// past its end, a list of functions, and a walk of one that grows.
#[test]
fn arrays_changed_through_untyped_values() -> TestResult {
    verify_node_parity("arrays_changed_through_untyped_values")
}

/// Behaviour: a walk of an array through an `unknown` reads the array itself, also in a
/// program that links no list.
#[test]
fn array_grown_while_walked_untyped() -> TestResult {
    verify_node_parity("array_grown_while_walked_untyped")
}

/// Behaviour, against Node: the list a library function hands its callback for
/// every element is one array on both sides. What the function, a callback or
/// an earlier turn wrote is read by the next callback, also where two lists take
/// turns, where a callback calls the function again, keeps the list, throws or
/// answers a promise, and for a list of functions.
///
/// Cost, on the same source: the adapter of a callback lent to one call keeps
/// the list it converted, so its elements are converted once per call and not
/// once per element.
#[test]
fn a_list_handed_to_every_callback_is_one_array() -> TestResult {
    let program = verified_program("list_handed_to_every_callback", &[])?;
    for expected in [
        "let smelt_kept_list2 = ::std::cell::Cell::new(None);",
        "smelt_kept_list2.set(Some(smelt_list.clone()))",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a typed list that is handed over as `unknown`, and is an
/// `any[]` past an `Array.isArray` test, is the caller's list still. The program has
/// nothing else that asks for the link between the two.
#[test]
fn a_typed_list_cut_as_unknown_is_cut() -> TestResult {
    verify_node_parity("typed_list_cut_as_unknown")
}

/// Behaviour, against Node: a typed list is written where only `unknown` or `any` is
/// known of it: past a test or an assertion, by `Reflect`, through a parameter of
/// `unknown[]`, in a `try` and in a loop over an iterator, out of a record, a list and
/// a `Map`, and where a type parameter stands for it. Each side sees what the other
/// wrote.
#[test]
fn typed_lists_are_written_as_untyped() -> TestResult {
    verify_node_parity("typed_lists_written_as_untyped")
}
