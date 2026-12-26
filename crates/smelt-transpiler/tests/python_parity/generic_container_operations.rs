//! What an operation does with the items of a generic container.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Every function of the fixture that takes a container of a type parameter,
/// or carries a value of one through `Any`.
const TYPED: &[&str] = &[
    "changes_a_set",
    "merges_sets",
    "empties_a_set",
    "grows_a_list",
    "moves_in_a_list",
    "empties_a_list",
    "looks_in_a_list",
    "sorts_by",
    "changes_a_dict",
    "changes_a_default_dict",
    "changes_an_ordered_dict",
    "counts",
    "changes_a_deque",
    "round_trip",
];

/// Behaviour, against `CPython`: the containers of a type parameter are changed
/// in place, and what is stored in one is the caller's own object, by `is` and
/// by an append through the other name.
///
/// Types: an operation that only stores, moves or removes items, or that the
/// type argument answers, leaves the parameter a Rust generic.
#[test]
fn operations_that_only_move_items() -> TestResult {
    let program = verified_program("operations_that_only_move_items")?;
    for name in TYPED {
        let body = generated_fn(&program, name)?;
        ensure(
            ["<T: ", "<V: ", "<K: "]
                .iter()
                .any(|start| body.starts_with(start)),
            format!("`{name}` lost its type parameter:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: generic functions take an `OrderedDict[K, V]`, a
/// `defaultdict[K, V]` and a `Counter[K]`, and change the caller's own.
///
/// Types: each function is generic over what the container holds.
#[test]
fn library_containers_of_type_parameters() -> TestResult {
    let program = verified_program("library_containers_of_type_parameters")?;
    for name in ["first_key", "rotate", "add", "grouped", "most"] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with("<K: "),
            format!("`{name}` lost its type parameters:\n{body}"),
        )?;
    }
    Ok(())
}
