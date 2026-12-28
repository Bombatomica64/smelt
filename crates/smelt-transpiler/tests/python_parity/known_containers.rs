//! Containers whose items no annotation says, or says less of than the program does.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `dict`, `list`, `Counter` and the others named in an
/// annotation without the types of their items, changed through that name.
#[test]
fn bare_collections() -> TestResult {
    verified_program("bare_collections").map(drop)
}

/// Behaviour, against `CPython`: containers made empty without an annotation and
/// filled by later statements, by nested functions and through containers in them.
///
/// Type preservation: the container has the type of what is put in it.
#[test]
fn containers_filled_later() -> TestResult {
    let program = verified_program("containers_filled_later")?;
    ensure(
        program.contains("SmeltRecord<String, SmeltList<SmeltPyInt>>"),
        "a dictionary filled with lists of `int` lost its type",
    )?;
    ensure(
        program.contains("= 2.5; (*smelt_capture_items"),
        "a list took the type of what an inner function puts in its own",
    )
}

/// Behaviour, against `CPython`: a slot declared `dict[K, V]` that only ever holds a
/// `defaultdict`, an `OrderedDict` or a `Counter` acts and prints as one.
#[test]
fn dict_slots_of_subclasses() -> TestResult {
    verified_program("dict_slots_of_subclasses").map(drop)
}

/// Behaviour, against `CPython`: a `dict` that a caller or another scope gives stays
/// one where the function stores a `Counter` in the same name on another path.
#[test]
fn dict_slots_given_from_outside() -> TestResult {
    verified_program("dict_slots_given_from_outside").map(drop)
}

/// Behaviour, against `CPython`: loops, `in`, `sorted`, `list`, `set` and `update` over
/// a value that is one of several iterables, and displays with empty containers in them.
#[test]
fn walked_unions() -> TestResult {
    verified_program("walked_unions").map(drop)
}

/// Behaviour, against `CPython`: `str` and `repr` of a union whose members are
/// containers with `None` in them.
#[test]
fn unions_with_none() -> TestResult {
    verified_program("unions_with_none").map(drop)
}

/// Behaviour, against `CPython`: a dictionary of instances in a module variable that
/// functions read.
///
/// Type preservation: its values are of their class.
#[test]
fn module_tables_of_instances() -> TestResult {
    let program = verified_program("module_tables_of_instances")?;
    ensure(
        !program.contains("SmeltPyValue") && !program.contains("SmeltUnknown"),
        "the values of a module's dictionary lost their class",
    )
}
