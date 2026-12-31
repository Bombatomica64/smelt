//! Python dicts whose keys have several types, may be absent or have no static
//! type, and what removes an entry.

use crate::common::TestResult;
use crate::verified_program;

/// Two names of one dict see each other's writes, whatever its keys are.
#[test]
fn a_dict_is_shared_by_its_names() -> TestResult {
    verified_program("shared_dict_of_any_key")?;
    verified_program("shared_dict_of_optional_key").map(drop)
}

/// Keys of several types in one dict or set: equal numbers are one key.
#[test]
fn keys_of_several_types() -> TestResult {
    verified_program("dict_keys_of_several_types")?;
    verified_program("dicts_of_wide_keys_in_a_class").map(drop)
}

/// `del d[k]` raises `KeyError` as `d.pop(k)` does, and both change a dict held
/// by a module variable or an attribute.
#[test]
fn removing_an_entry() -> TestResult {
    for name in [
        "dict_removal_of_a_missing_key",
        "dict_removal_from_a_field",
        "dict_removal_from_a_global",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// A key of no static type hashes as the object it holds, and a list, a dict, a
/// set and an instance with no hash raise out of every lookup and store.
#[test]
fn keys_with_no_hash_raise() -> TestResult {
    for name in [
        "unhashable_values",
        "unhashable_instances",
        "unhashable_lookups",
    ] {
        verified_program(name)?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: the keys of a `dict[int, V]` walked in a
/// program that also has a generator, whose generated Rust did not compile.
#[test]
fn dict_keys_beside_a_generator() -> TestResult {
    verified_program("dict_keys_beside_a_generator").map(|_| ())
}

/// Behaviour, against `CPython`: `d[key] = value` on a `dict[Any, V]` inside a
/// `try`, in a function, a method, a loop, a closure and at module level, and
/// after a narrowing. The store was left out where the key had a type of its own.
#[test]
fn stores_inside_a_try() -> TestResult {
    verified_program("stores_inside_a_try").map(|_| ())
}

/// Behaviour, against `CPython` 3.14: the `TypeError` of a key or a member that
/// cannot be hashed names its type, what it was used as, and the part of it to
/// blame, for `Any` and typed keys, in each operation of a dict and a set.
#[test]
fn unhashable_keys() -> TestResult {
    verified_program("unhashable_keys")?;
    verified_program("unhashable_parts_of_typed_keys").map(drop)
}

/// Behaviour, against `CPython`: a key of another type than the dict's or the
/// set's is found where some key equals it (`True in {1.0: "a"}`), at `in`,
/// `get`, `pop`, `setdefault`, `del`, `remove` and `discard`; `s.remove(x)` of
/// no member raises a `KeyError`.
#[test]
fn keys_of_another_type() -> TestResult {
    verified_program("keys_of_another_type").map(|_| ())
}

/// Behaviour, against `CPython`: a list, a dict or a set that a union or a tuple
/// used as a key holds is refused when it is there, and a union that is no key of
/// the program needs no hash.
#[test]
fn containers_in_keys() -> TestResult {
    verified_program("containers_in_keys").map(|_| ())
}

/// `1` and `1.0` of a union are one key of a set and a dict, though only the float
/// offers an integer. A text literal, an enum member and a number stay apart.
#[test]
fn literals_and_numbers_as_keys() -> TestResult {
    verified_program("literals_and_numbers_as_keys").map(|_| ())
}

/// A view of values is a key, and a deque, a mapping and the other views have no
/// hash, inside a tuple and beside another type as well.
#[test]
fn collections_and_views_as_keys() -> TestResult {
    verified_program("collections_and_views_as_keys").map(|_| ())
}
