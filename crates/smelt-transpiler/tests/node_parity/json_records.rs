//! Records that a typed `JSON.parse` builds.

use crate::common::{TestResult, ensure, generated_fn};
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

/// Behaviour, against Node: a value parsed straight into a parameter arrives,
/// and a JSON `null` does too: a test of it answers false and its first use as
/// an object throws. A property, an element and a parameter that admit both
/// `null` and `undefined` tell them apart.
///
/// Types: the value is decoded into the parameter's own type.
#[test]
fn json_parse_arguments() -> TestResult {
    let program = verified_program("json_parse_arguments", &[])?;
    let sum = generated_fn(&program, "sum")?;
    ensure(
        sum.contains("o: Option<Option<Num>>") && !sum.contains("SmeltUnknown"),
        format!("the parameter does not take the parsed record:\n{sum}"),
    )
}
