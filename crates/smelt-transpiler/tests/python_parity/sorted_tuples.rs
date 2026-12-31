//! Tuples sorted and unpacked, and the functions that say how: `operator`'s,
//! lambdas with a name, and the orders of a dataclass.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `list.sort()` takes what `sorted()` does:
/// tuples, nested ones, ones with a `float`, `reverse=True` and keys.
///
/// Types: a list of `(str, int)` sorts with Rust's own order.
#[test]
fn tuples() -> TestResult {
    let program = verified_program("tuples_sorted")?;
    ensure(
        program.contains(".sort();"),
        format!("missing `.sort();` in:\n{program}"),
    )
}

/// Behaviour, against `CPython`: tuples of instances, optionals, mixed numbers
/// and `nan`, and lists of lists: a `None` met by a value is a `TypeError`.
#[test]
fn tuples_by_their_items() -> TestResult {
    verified_program("tuples_that_order_by_their_items").map(drop)
}

/// Behaviour, against `CPython`: `tuple[int, ...]` and pairs from `zip`,
/// `enumerate` and `dict.items()` sort by length and item.
#[test]
fn tuples_of_any_length() -> TestResult {
    verified_program("tuples_of_any_length_sorted").map(drop)
}

/// Behaviour, against `CPython`: nested, starred and swapped targets, each
/// iterable, and the `ValueError` of a wrong count.
#[test]
fn targets() -> TestResult {
    verified_program("targets_unpacked").map(drop)
}

/// Behaviour, against `CPython`: tuples of any length and starred names as the
/// targets of loops and comprehensions, and a tuple of one of several lengths
/// stored where any length is declared.
#[test]
fn targets_of_any_length() -> TestResult {
    verified_program("tuples_of_any_length_unpacked").map(drop)
}

/// Behaviour, against `CPython`: tuples of any length as items, keys, members
/// and parameters.
#[test]
fn variable_tuples() -> TestResult {
    verified_program("variable_tuples").map(drop)
}

/// Behaviour, against `CPython`: `itemgetter`, `attrgetter`, `methodcaller`,
/// whose arguments are computed once, and the operators as functions: as keys,
/// passed on, called at once, and held by a name.
#[test]
fn operator_functions() -> TestResult {
    verified_program("operator_functions").map(drop)
}

/// Behaviour, against `CPython`: a lambda no annotation types, passed by its
/// name, and one of the module read in a function.
#[test]
fn named_lambdas() -> TestResult {
    verified_program("lambdas_named_and_passed").map(drop)
}

/// Behaviour, against `CPython`: `map(f, xs, ys)` stops at the shortest and
/// calls `f` as its items are taken.
#[test]
fn map_of_several() -> TestResult {
    verified_program("map_of_several_iterables").map(drop)
}

/// Behaviour, against `CPython`: `@dataclass(order=True)` compares the fields,
/// without those of `compare=False`, of two instances of one class; of two
/// classes it is a `TypeError`. `max(a, b, key=f)` takes any values.
#[test]
fn ordered_dataclasses() -> TestResult {
    verified_program("ordered_dataclasses").map(drop)
}

/// Behaviour, against `CPython`: `<` of two tuples or lists asks the orders of
/// the instances in them.
#[test]
fn ordered_dataclasses_in_tuples() -> TestResult {
    verified_program("ordered_dataclasses_in_tuples").map(drop)
}

/// Behaviour, against `CPython`: a starred name takes a new list of what is
/// left of a tuple whose length is known, at any depth of the target of a loop,
/// a comprehension, a generator or an assignment.
#[test]
fn starred_names() -> TestResult {
    verified_program("starred_names_of_known_tuples").map(drop)
}

/// Behaviour, against `CPython`: the orders of two tuples of other lengths or
/// item types are those of the first items that differ, an `int` beside a
/// `float` by its exact value.
#[test]
fn tuples_of_other_items() -> TestResult {
    verified_program("tuples_of_other_items_ordered").map(drop)
}
