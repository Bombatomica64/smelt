//! The keys and the items of containers that Rust has no `==` or `Hash` for.
//!
//! Each is found as `CPython` finds it: by its hash and `==`, or by being the same one.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a `Counter`, a `defaultdict` and an `OrderedDict`
/// keyed by a float, a tuple with one, an instance and one that writes `__eq__`.
#[test]
fn collections_find_a_key_as_a_dict_does() -> TestResult {
    verified_program("collections_keyed_as_dicts").map(drop)
}

/// Behaviour, against `CPython`: a function as a key, as an item of each
/// sequence, and inside another container, with the error where there is none.
#[test]
fn a_function_is_found_by_being_the_same_one() -> TestResult {
    verified_program("functions_in_containers").map(drop)
}

/// Behaviour, against `CPython`: a generic function and a generic class that key
/// a collection by their type parameter. It stays a Rust generic.
#[test]
fn a_type_parameter_keys_a_collection() -> TestResult {
    let source = verified_program("generic_collection_keys")?;
    ensure(
        !source.contains("SmeltUnknown"),
        "a key of a type parameter is erased",
    )
}

/// Behaviour, against `CPython`: one generic function called with the keys of
/// both ways to store a dict, a record and a map, answers each caller's own.
#[test]
fn one_function_keys_dicts_of_two_kinds() -> TestResult {
    verified_program("generic_keys_of_two_kinds").map(drop)
}
