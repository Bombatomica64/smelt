//! Lists and sets made of the items of two others.
//!
//! `[1.5] + [2]` holds a `float` and an `int`: each item stays the object it was. On
//! main two containers of different items had no sum, and the methods of a set took
//! nothing but one other set of the same type.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: `+`, `|`, `&`, `-` and `[*xs, *ys]` of `int`, `float`,
/// `bool`, an `Enum` and tuples of them, and the same given to a `list[float]`.
#[test]
fn items_of_two_types_side_by_side() -> TestResult {
    verified_program("containers_joined_with_others")?;
    verified_program("chains_of_several_types").map(drop)
}

/// Behaviour, against `CPython`: every method of a set with lists, tuples, ranges,
/// texts, dictionaries, generators and an `Any`, with none and with several arguments.
#[test]
fn a_set_takes_the_items_of_any_iterable() -> TestResult {
    verified_program("set_methods_of_iterables").map(drop)
}

/// Behaviour, against `CPython`: of two equal members an intersection answers that of
/// the smaller set.
#[test]
fn an_intersection_answers_the_members_of_the_smaller_set() -> TestResult {
    verified_program("equal_members_of_a_set").map(drop)
}
