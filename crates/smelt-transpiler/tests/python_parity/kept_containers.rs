//! Containers a program reads where they are: no copy stands for one, in a loop that
//! changes it or in a slot of an abstract collection.
use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a loop over an `OrderedDict`, a `defaultdict`, a
/// `Counter` or a `deque` raises once it changed it, by the rule of each.
#[test]
fn loops_that_change_their_collection() -> TestResult {
    verified_program("collection_loops").map(drop)
}

/// Behaviour, against `CPython`, and the generated Rust: the same loops over values of
/// a type parameter. A step of one answers a position, and what it raises carries no
/// value either, so the program needs no untyped runtime.
#[test]
fn loops_over_values_of_a_type_parameter() -> TestResult {
    let program = verified_program("generic_collection_loops")?;
    ensure(
        !program.contains("SmeltUnknown"),
        "a loop over a generic collection needs no untyped value",
    )
}

/// Behaviour, against `CPython`: a variable, a module variable and a parameter
/// annotated `Iterable`, `Collection` or `Sequence` is the view, range, tuple or dict
/// it is given.
#[test]
fn slots_of_abstract_collections() -> TestResult {
    verified_program("iterable_slots").map(drop)
}

/// Behaviour, against `CPython`: the same views, loops and slots over literal texts
/// (`Literal["left", "right"]`), which the program holds as the variants of an enum.
#[test]
fn containers_of_literal_texts() -> TestResult {
    let program = verified_program("literal_texts_kept")?;
    ensure(
        program.contains("smelt_variants!(Side"),
        "the texts of `Side` are the variants of an enum",
    )
}

/// Behaviour, against `CPython`: an `OrderedDict` held as `Any`, whose loop raises
/// once a key was moved, and its `move_to_end` and `popitem(last)`.
#[test]
fn ordered_dicts_without_a_type() -> TestResult {
    verified_program("ordered_dict_without_type").map(drop)
}
