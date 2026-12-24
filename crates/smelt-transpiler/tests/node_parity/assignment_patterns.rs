//! Assignments whose left side is a pattern.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: `[a, b = 1, ...rest] = value` and
/// `({ a, b: place } = value)` store every part of the pattern, to any place,
/// from any iterable, as a statement, an expression and a loop head. The rest
/// used to be dropped and the default ignored.
///
/// Type preservation, on the same source: the parts are typed reads of the
/// list, with nothing erased on the way.
#[test]
fn assignment_patterns() -> TestResult {
    let program = verified_program("assignment_patterns", &[])?;
    for name in ["rest", "fallback", "chained", "nested"] {
        let body = generated_fn(&program, name)?;
        ensure(
            !body.contains("SmeltUnknown"),
            format!("`{name}` erases a part of its pattern:\n{body}"),
        )?;
    }
    Ok(())
}
