//! Unions whose every arm is iterable, and iterators read back from `unknown`.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `entries ?? []`, `cond ? set : list` or a union parameter in an
/// `Iterable<T>` slot was refused: each arm gives its own fresh iterator.
#[test]
fn a_union_of_iterables_is_iterable() -> TestResult {
    verify_node_parity("unions_of_iterables")
}

/// `for...of`, spread, `Array.from`, `yield*` and patterns over such a union:
/// a loop over `entries ?? []` ran zero times.
#[test]
fn a_union_of_iterables_is_iterated() -> TestResult {
    verify_node_parity("iterated_unions")
}

/// The same over a type parameter, where the union is stored erased.
#[test]
fn a_union_of_a_type_parameter_is_iterated() -> TestResult {
    verify_node_parity("iterated_unions_of_generic_classes")
}

/// `for (const x of set ?? [])` read the set by position and got `undefined`;
/// the same loop over a set or a list, a map or a list, and a live set.
#[test]
fn a_set_or_a_list_is_iterated() -> TestResult {
    verify_node_parity("loops_over_set_or_list")
}

/// `value as Iterator<number>` drives the iterator the erased value is, one
/// step at a time.
#[test]
fn an_erased_iterator_is_read_back() -> TestResult {
    verify_node_parity("erased_iterators_read_back")
}

/// `new R()` hands `entries ?? []` on as the `Iterable<[K, V]>` it is, and a
/// generator with a result of its own is an arm like any other.
#[test]
fn an_empty_list_stands_for_an_absent_iterable() -> TestResult {
    verify_node_parity("iterables_beside_an_empty_list")
}
