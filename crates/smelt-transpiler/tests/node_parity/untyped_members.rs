//! Members of an object of type `any`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: accessors by the name the source gives them, methods and
/// getters that answer functions, a `null` given where `undefined` means something else,
/// arguments left out, `slice` with absent ends, and the text a string method makes of an
/// argument that is no string.
///
/// Type preservation, on the same source: the two absences of a parameter stay apart.
#[test]
fn untyped_members() -> TestResult {
    let program = verified_program("untyped_members", &[])?;
    ensure(
        program.contains("fn tell(&self, name: JsString, extra: Option<Option<JsString>>)"),
        "the two absences of a parameter are one",
    )
}
