//! The pattern of `split`, `replace` and `replaceAll`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a pattern whose type is `RegExp | string`, or that
/// may be absent, is used as the value it holds, and an `undefined` separator
/// leaves the text in one piece. A held `RegExp` used to be turned into its
/// text, so nothing was split or replaced.
///
/// Type preservation, on the same source: the declared arm is matched on the
/// union itself, and the pattern is never erased to find it.
#[test]
fn regexp_or_text_patterns() -> TestResult {
    let program = verified_program("regexp_or_text_patterns", &[])?;
    for (name, arm) in [
        ("splits", "::M0(smelt_regexp)"),
        ("replaces", "::M0(smelt_regexp)"),
        ("first", "if let Some(smelt_regexp) = &"),
    ] {
        let body = program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .map_or("", |(body, _)| body);
        ensure(
            body.contains(arm) && !body.contains("SmeltUnknown"),
            format!("`{name}` does not match its pattern's own arms:\n{body}"),
        )?;
    }
    Ok(())
}
