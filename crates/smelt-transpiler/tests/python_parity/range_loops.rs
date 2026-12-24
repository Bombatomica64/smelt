//! Loops over `range(...)`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A loop over `range(...)` or `reversed(range(...))` counts: any step, bounds
/// past `i64`, bounds the body rebinds, a zero step that raises, and a range
/// far too long to list, also under `enumerate` and `zip`. A `range` stored in a
/// name still has a length, items and membership.
#[test]
fn range_loops() -> TestResult {
    let sources = verified_program("range_loops")?;
    ensure(
        sources.contains("SmeltPyRange::new(&SmeltPyInt::Small(0), &n, "),
        "`for i in range(n)` should count, not build the list of its elements",
    )
}

/// The start, stop and step are read once: the body writes the field, nested
/// field, module variable, list element or dict value each came from.
#[test]
fn range_bound_places() -> TestResult {
    verified_program("range_bound_places").map(|_sources| ())
}
