//! A value of type `Any` as the key of a typed dictionary and the item of a typed set.

use crate::common::{TestResult, ensure};
use crate::{verified_difference, verified_program};

/// Behaviour, against `CPython`: a key of type `Any` that is stored (`d[k] =`, `+=`,
/// `setdefault`, `add`, `defaultdict`, `Counter`) is a key of the dictionary's type, for
/// `str`, `int`, `float`, `bool`, tuple and optional keys. One that is looked for (`in`,
/// `get`, `pop`, `d[k]`, `del`, `discard`, `remove`) and has another type is not there,
/// equal numbers are one key, and a list or a dictionary raises `TypeError`.
///
/// Type preservation: the dictionaries keep their declared keys.
///
/// Planted defects (each restored after): a store that reads the key by JavaScript's
/// rule (`key_is_property_text` true for Python) fails `untyped_keys_everywhere` and
/// `untyped_keys_of_another_type`, and a lookup by the key's text (`as_key` of
/// `py_str(value)`) fails this test and `untyped_keys_of_another_type`.
#[test]
fn untyped_keys() -> TestResult {
    let program = verified_program("untyped_keys")?;
    for typed in [
        "SmeltRecord<String, SmeltPyInt>",
        "SmeltRecord<SmeltPyInt, SmeltPyInt>",
        "SmeltPrimSet<String>",
    ] {
        ensure(
            program.contains(typed),
            format!("a container lost its `{typed}`"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: the same keys in displays and comprehensions, `update`,
/// `dict(pairs)`, `|=`, unpacking, a store inside another store, an attribute, and keys
/// that are tuples with an `Any` inside.
#[test]
fn untyped_keys_everywhere() -> TestResult {
    verified_program("untyped_keys_everywhere").map(drop)
}

/// Requirement (`docs/python-differences.md`): a key of another type than the one
/// declared raises `TypeError` where it is stored, and is never stored as its text. One
/// that is read first (`d[k] += 1`, `d[k].append(x)`) raises `KeyError`, as in `CPython`.
#[test]
fn untyped_keys_of_another_type() -> TestResult {
    verified_difference("untyped_keys_of_another_type").map(drop)
}

/// Behaviour, against `CPython`: a typed dictionary that becomes an `Any` keeps its keys,
/// of every type.
#[test]
fn untyped_dictionaries() -> TestResult {
    verified_program("untyped_dictionaries").map(drop)
}

/// Behaviour, against `CPython`: a `Counter`, a `deque` and a set of a declared item type
/// are made from a generator, a call or a `map` with items of type `Any`, each of which
/// is read.
#[test]
fn containers_of_untyped_items() -> TestResult {
    verified_program("containers_of_untyped_items").map(drop)
}

/// Behaviour, against `CPython`: `{}` and a dictionary with only the key `None` beside a
/// value of another type (`{} or "no"`, `{} if flag else rows`).
#[test]
fn empty_dictionaries_in_alternatives() -> TestResult {
    verified_program("empty_dictionaries_in_alternatives").map(drop)
}
