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
