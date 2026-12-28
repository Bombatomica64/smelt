//! Members of an `Enum` as the text and the numbers they are.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: `%`, `str.format` and `f"{level:>5}"` of members, and
/// the methods of `str` on those of a `StrEnum`.
#[test]
fn members_in_formats_and_as_text() -> TestResult {
    verified_program("enum_members_in_formats")?;
    verified_program("str_enum_members_as_text").map(drop)
}

/// A number or a text finds the member it equals among the members of a set
/// and the keys of a dictionary, whatever the lookup.
#[test]
fn enum_members_found_by_value() -> TestResult {
    verified_program("enum_members_found_by_value").map(drop)
}

/// A container of members equals one of the texts or numbers they are.
#[test]
fn enum_containers_equal_values() -> TestResult {
    verified_program("enum_containers_equal_values").map(drop)
}
