//! Records that a typed `JSON.parse` builds.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: such a record inside a property, an optional one, a
/// list, a tuple, a class and a record two levels up is written by
/// `JSON.stringify` with the keys its type does not declare; and a getter in a
/// record held by another runs once for each time it is written.
///
/// Types: a record that keeps undeclared keys derives no serde, so neither does
/// any struct holding one. The derive used to be written on the holder, and the
/// generated crate did not compile.
#[test]
fn json_record_inside_others() -> TestResult {
    let program = verified_program("json_record_inside_others", &[])?;
    ensure(
        !program.contains("serde::Serialize, serde::Deserialize)]\nstruct Strict")
            && program.contains("struct Strict {\n    part: Part,"),
        "a record holding a parsed one derives no serde and keeps it typed",
    )
}
