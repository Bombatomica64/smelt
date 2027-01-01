//! The members of an `IntEnum`: numbers with a name.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a member prints as its number, has its name,
/// compares and counts as its number, and is found by either.
#[test]
fn members_have_a_name_and_a_number() -> TestResult {
    let program = verified_program("int_enum_members")?;
    ensure(
        program.contains("fn named(x: &Level)"),
        "a parameter declared `Level` should take the class",
    )?;
    verified_program("int_enum_methods").map(drop)
}

/// Behaviour, against `CPython`: a member goes wherever an `int` does.
#[test]
fn members_are_ints() -> TestResult {
    verified_program("int_enum_as_int").map(drop)
}

/// Behaviour, against `CPython`: a member keeps its class in a list, as a key,
/// in an `Any` and in a field, and is a number in JSON.
#[test]
fn members_in_containers() -> TestResult {
    verified_program("int_enum_in_containers").map(drop)
}

/// Behaviour, against `CPython`: the members of any `Enum` are keys.
#[test]
fn enum_members_are_keys() -> TestResult {
    verified_program("enum_keys").map(drop)
}

/// Behaviour, against `CPython`: containers of different item types are equal
/// when their items are, a number of one type to that of another among them.
#[test]
fn equality_of_containers_of_numbers() -> TestResult {
    verified_program("equality_of_containers").map(drop)
}

/// Behaviour, against `CPython`: the `__hash__` an `IntEnum`, a `StrEnum` or a named tuple
/// writes is what its values hash by, also at a union and where no type is known.
#[test]
fn hash_of_enum_members_and_named_tuples() -> TestResult {
    verified_program("hash_of_enum_members_and_named_tuples").map(drop)
}
