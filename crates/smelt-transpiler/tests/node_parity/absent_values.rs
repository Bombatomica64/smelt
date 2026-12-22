//! `null` and `undefined` where a value crosses between types.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a `number | null` given to a `T | undefined`, a
/// `number | undefined` given to a `T | null`, a type with both, and the same
/// for results, keep the absent value they hold. A `null` used to arrive as
/// `undefined`, and an `undefined` result as `NaN`.
///
/// Type preservation, on the same source: the caller's values keep their
/// types; `lastOf`'s result is stored with a layer for each absent value.
#[test]
fn absence_across_generic_calls() -> TestResult {
    let program = verified_program("absence_across_generic_calls", &[])?;
    ensure(
        program.contains(": Option<Option<f64>> = match last_of("),
        format!("the result is stored at its own type:\n{program}"),
    )
}
