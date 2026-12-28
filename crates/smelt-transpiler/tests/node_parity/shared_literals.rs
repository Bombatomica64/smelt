//! String literals, whose text every evaluation shares.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A literal's text is built once. What one evaluation's holder appends to it
/// never shows in another's, in a loop, a field default, a map key, an erased
/// value or a text with a lone surrogate. A `switch` tells half a surrogate pair
/// from the U+FFFD it prints as.
///
/// Layout, on the same source: a function that keeps a literal copies the shared
/// text, and none builds it.
#[test]
fn shared_literals() -> TestResult {
    let program = verified_program("shared_literals", &[])?;
    for name in ["start", "repeated", "grown", "described"] {
        let body = program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}"))
            .map_or("", |(body, _)| body);
        ensure(
            body.contains("smelt_text!(\"")
                && !body.contains("JsString::from(\"")
                && !body.contains("JsString::new()"),
            format!("`{name}` builds a literal's text:\n{body}"),
        )?;
    }
    Ok(())
}
