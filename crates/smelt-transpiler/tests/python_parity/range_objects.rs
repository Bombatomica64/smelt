//! A Python `range` that a program holds: the object, not the list of its numbers.
use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a range in fields, parameters, results, unions and
/// containers, printed, compared, hashed, sliced, indexed and searched.
#[test]
fn held_ranges() -> TestResult {
    verified_program("range_held").map(drop)
}

/// Behaviour, against `CPython`: a range in `match`, defaults, keys, loops and
/// displays, and one with bounds past 64 bits.
#[test]
fn ranges_in_other_places() -> TestResult {
    verified_program("range_more").map(drop)
}

/// Behaviour, against `CPython`: equal ranges are one key, in a dictionary, in a set,
/// inside a tuple and as a field of a frozen dataclass, with one hash.
#[test]
fn ranges_as_keys() -> TestResult {
    verified_program("range_keys").map(drop)
}

/// Behaviour, against `CPython`: a range that is a part of a key goes by its numbers,
/// in tuples of a written and of any length and in unions, also past 64 bits.
#[test]
fn ranges_as_parts_of_keys() -> TestResult {
    let program = verified_program("range_keys_in_parts")?;
    ensure(
        !program.contains("SmeltUnknown"),
        "the program carries the untyped runtime",
    )
}

/// Behaviour, against `CPython`: `==` of two arms of a union that hold values of the
/// library: of different kinds they are never equal, and no erased copy is compared.
#[test]
fn library_values_in_a_union() -> TestResult {
    let program = verified_program("library_values_in_a_union")?;
    ensure(
        !program.contains("SmeltUnknown"),
        "the program carries the untyped runtime",
    )
}

/// Behaviour, against `CPython`: ranges as members and keys, and as values of no
/// static type, among them the length no machine integer counts.
#[test]
fn untyped_ranges() -> TestResult {
    verified_program("range_untyped").map(drop)
}

/// Behaviour, against `CPython`: `(*items, x)` where only the run tells how many
/// items there are.
#[test]
fn tuple_displays_of_any_length() -> TestResult {
    verified_program("tuple_displays_spread").map(drop)
}
