//! `TypedDict`: a struct with a field for each key, which behaves as the `dict` it is.

use super::class_methods_across_modules::verified_modules;
use crate::common::{TestResult, ensure};
use crate::{verified_difference, verified_program};

/// Behaviour, against `CPython`: `print`, iteration and the views follow the order the
/// keys were written in, not that of the class; a removed key comes back last; a key
/// that is missing raises `KeyError`, and one with `None` for its value is there.
///
/// Type preservation: a key is a field of its own type, and one that may be missing an
/// `Option` of it.
#[test]
fn typed_dict_keys() -> TestResult {
    let program = verified_program("typed_dict_keys")?;
    ensure(
        program.contains("    x: SmeltPyInt,\n")
            && program.contains("    label: Option<String>,\n"),
        "a key of a TypedDict is no field of its type",
    )
}

/// Behaviour, against `CPython`: `{**a, "id": 2}`, `update`, `|`, `|=`, `copy`,
/// `Row(..)`, and `==` with another and with a plain dictionary.
#[test]
fn typed_dict_copies() -> TestResult {
    verified_program("typed_dict_copies").map(drop)
}

/// Behaviour, against `CPython`: a class made of another has its keys, `total=False`
/// and `Required` say which ones may be missing, and one object is changed through the
/// type of its base.
#[test]
fn typed_dict_inheritance() -> TestResult {
    verified_program("typed_dict_inheritance").map(drop)
}

/// Behaviour, against `CPython`: a slot of no static type holds the same object, which
/// is a `dict` there: `isinstance`, `type`, its methods and `|=`. A key the class does
/// not declare is kept, from JSON too.
#[test]
fn typed_dict_as_object() -> TestResult {
    verified_program("typed_dict_as_object").map(drop)
}

/// Behaviour, against `CPython`: a change made only through `Any` is seen by the typed
/// name.
#[test]
fn typed_dict_changed_as_any() -> TestResult {
    verified_program("typed_dict_changed_as_any").map(drop)
}

/// Behaviour, against `CPython`: `if d["kind"] == "a"` and `match d["kind"]` tell the
/// classes of a union apart, with the reads of keys that only some have.
#[test]
fn typed_dict_unions() -> TestResult {
    verified_program("typed_dict_unions").map(drop)
}

/// Behaviour, against `CPython`: stores, `+=` and unpacking into a union, where a key
/// may be missing in one class and not in the other.
#[test]
fn typed_dict_union_writes() -> TestResult {
    verified_program("typed_dict_union_writes").map(drop)
}

/// Behaviour, against `CPython`: `TypedDict("Name", {..})` with keys that are no Python
/// names, and displays in slots of a union, a list, a default and a comprehension.
#[test]
fn typed_dict_forms() -> TestResult {
    verified_program("typed_dict_forms").map(drop)
}

/// Behaviour, against `CPython`: nested and generic classes, `f(**d)`, a `Mapping`
/// parameter, and displays in containers and in both sides of a conditional.
#[test]
fn typed_dict_places() -> TestResult {
    verified_program("typed_dict_places").map(drop)
}

/// Behaviour, against `CPython`: a class of another module read, constructed, extended
/// and spread.
#[test]
fn typed_dicts_of_modules() -> TestResult {
    verified_modules("typed_dicts_of_modules")
}

/// Behaviour, against `CPython`: `**options: Unpack[Row]` in a function, a method and a nested
/// function, called with keywords and with `**row`.
///
/// Type preservation: the parameter is the struct.
#[test]
fn typed_dict_keywords() -> TestResult {
    let program = verified_program("typed_dict_keywords")?;
    ensure(
        program.contains("fn f(kw: &Opts)"),
        "the keywords of a TypedDict are no struct",
    )
}

/// A dictionary read as a `TypedDict` and the instance are one object: what is
/// written through either name, also below it, is read through the other, and
/// `is` finds one. So are an instance and the `Mapping` or `dict` it is passed as.
#[test]
fn typed_dict_same_dictionary() -> TestResult {
    verified_program("typed_dict_same_dictionary").map(drop)
}

/// A dictionary read as one class and, once that name is gone, as another; as a
/// union and a generic class; and the loops, tests and copies of a `Mapping`
/// that is an instance.
#[test]
fn typed_dict_by_other_names() -> TestResult {
    verified_program("typed_dict_by_other_names").map(drop)
}

/// A missing required key is a `KeyError` with the key, at any depth, and a
/// value of another type a `TypeError`. Both reach an enclosing `try`, from every
/// operation that can store or remove an entry.
#[test]
fn typed_dict_refusals() -> TestResult {
    verified_program("typed_dict_refusals").map(drop)
}

/// A dictionary that a method or operator used through `Any`, or a function given as a
/// `Callable[[Any], None]`, takes as a `TypedDict` is still the caller's. The
/// program has no other place that reads one, so each is a program of its own.
#[test]
fn typed_dict_taken_by_code_without_types() -> TestResult {
    verified_program("typed_dict_taken_by_method")?;
    verified_program("typed_dict_taken_by_operator")?;
    verified_program("typed_dict_taken_by_function").map(drop)
}

/// A dictionary read as a `TypedDict` where it stands, and no function that takes
/// an `Any`.
#[test]
fn typed_dict_read_in_place() -> TestResult {
    verified_program("typed_dict_read_in_place").map(drop)
}

/// A decided difference (`docs/python-differences.md`): what does not fit raises at
/// the read, or at the store through another name, and leaves the dictionary as it
/// was. One dictionary is not two `TypedDict`s at once.
#[test]
fn typed_dict_raises_early() -> TestResult {
    verified_difference("typed_dict_raises_early").map(drop)
}

/// An optional key that is added comes after the keys already there, whether or not
/// that is where the type declares it.
#[test]
fn typed_dict_key_order() -> TestResult {
    verified_program("typed_dict_key_order").map(drop)
}

/// A display with a key that only running tells, or that spreads a plain dictionary,
/// which may have keys the type does not declare, makes a `TypedDict` that has them. The programs
/// have no value without a static type.
#[test]
fn typed_dict_of_other_keys() -> TestResult {
    verified_program("typed_dict_computed_key")?;
    verified_program("typed_dict_from_plain").map(drop)
}

/// Dictionaries made only of others with the same keys have no place for more.
#[test]
fn typed_dict_of_its_own_keys() -> TestResult {
    let sources = verified_program("typed_dict_from_own")?;
    ensure(
        !sources.contains("smelt_rest:"),
        "a dictionary of declared keys keeps a place for others",
    )
}

/// Behaviour, against `CPython`: a function handed to `sorted` changes the dictionaries
/// it takes, which the list shows, though no variable of the program holds the function.
#[test]
fn typed_dict_taken_by_key() -> TestResult {
    verified_program("typed_dict_taken_by_key").map(drop)
}

/// Behaviour, against `CPython`, and no cost: a function that takes any value and is only
/// called by its name reads no dictionary as a `TypedDict`, so the containers of the
/// program are stored without a second name.
#[test]
fn typed_dict_printed() -> TestResult {
    let program = verified_program("typed_dict_printed")?;
    ensure(
        !program.contains("is_wide"),
        "a program that only prints has the storage of a dictionary with two names",
    )
}
