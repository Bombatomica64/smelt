//! String literals, whose text every evaluation shares.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A literal's text is built once. What one evaluation's holder appends to it
/// never shows in another's, in a loop, a field default, a map key, an erased
/// value or a text with a lone surrogate.
///
/// Layout, on the same source: a `switch` over literals only looks at them, so
/// it copies none.
#[test]
fn shared_literals() -> TestResult {
    let program = verified_program("shared_literals", &[])?;
    ensure(
        program.contains("smelt_text!(\"start\").clone()"),
        "a literal that is kept is a copy of the shared text",
    )?;
    ensure(
        !program.contains("JsString::from(\""),
        "no evaluation builds a literal's text",
    )?;
    Ok(())
}
