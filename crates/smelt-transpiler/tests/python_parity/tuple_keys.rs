//! Tuples as set members and dict keys.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Python hashes and compares a tuple by value, wherever it is a set member or
/// a dict key: nested, holding text, `None`, a `float`, a NaN or mixed numbers
/// (`1 == 1.0 == True`), and when it reaches the set as an `Any`. A set of
/// tuples of hashable scalars holds those tuples, never an erased value.
#[test]
fn tuple_set_members() -> TestResult {
    let sources = verified_program("tuple_set_members")?;
    for (container, held) in [
        ("SmeltPrimSet<(SmeltPyInt, SmeltPyInt)>", "set[tuple[int, int]]"),
        ("SmeltPrimSet<(String, String)>", "set[tuple[str, str]]"),
        ("SmeltPrimSet<((SmeltPyInt, String), bool)>", "a set of nested tuples"),
        ("SmeltJsSet<(f64, f64)>", "set[tuple[float, float]]"),
    ] {
        ensure(
            sources.contains(container),
            format!("{held} should be a `{container}`"),
        )?;
    }
    Ok(())
}
