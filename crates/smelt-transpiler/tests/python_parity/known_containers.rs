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

/// Behaviour, against `CPython`: `dict.get` with a default of another type than the
/// values answers one of the two; the module's `__doc__` is its cleaned docstring.
#[test]
fn dict_get_other_default() -> TestResult {
    verified_program("dict_get_other_default").map(drop)
}

/// A display that holds something holds what is put in it later too.
#[test]
fn displays_filled_later() -> TestResult {
    verified_program("displays_filled_later").map(drop)
}

/// A variable without an annotation holds every value it is given.
#[test]
fn variables_bound_again() -> TestResult {
    verified_program("variables_bound_again").map(drop)
}

/// An empty container is of the type of the place it goes to.
#[test]
fn containers_put_in_typed_places() -> TestResult {
    verified_program("containers_put_in_typed_places").map(drop)
}

/// A nested function's comprehension reads what the outer one's made.
#[test]
fn comprehensions_in_nested_functions() -> TestResult {
    verified_program("comprehensions_in_nested_functions").map(drop)
}

/// A `lambda` in `*args` takes its types from the parameter.
#[test]
fn lambdas_in_star_args() -> TestResult {
    verified_program("lambdas_in_star_args").map(drop)
}

/// Constructor fields take their element types from writes in other methods.
/// A false empty dictionary falls back to a fresh one, a populated one stays shared.
#[test]
fn containers_in_fields() -> TestResult {
    let program = verified_program("containers_in_fields")?;
    for field in [
        "rows: SmeltRecord<String, SmeltPyInt>",
        "history: SmeltList<String>",
        "visited: SmeltPrimSet<SmeltPyInt>",
        "entries: SmeltRecord<String, Entry>",
        "events: SmeltRecord<String, (SmeltPyInt, String)>",
    ] {
        ensure(program.contains(field), format!("lost field type {field}"))?;
    }
    Ok(())
}
