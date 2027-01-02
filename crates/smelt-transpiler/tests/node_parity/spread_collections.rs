//! Spreads of values that are no list.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a tuple, a union of tuples, a `Map`, a `Headers`, a
/// `URLSearchParams` and a `FormData` spread into a list of their own.
///
/// Type preservation, on the same source: the spread of a tuple of texts is a list of
/// texts.
#[test]
fn spread_collections() -> TestResult {
    let program = verified_program("spread_collections", &[])?;
    ensure(
        program.contains("let all: SmeltList<JsString>"),
        "the spread of a tuple of texts is not a list of texts",
    )
}
