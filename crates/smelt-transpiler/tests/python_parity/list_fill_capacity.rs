//! Lists created with room for what a counted loop pushes.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against `CPython`: `append` over `range`, over a list and in a
/// comprehension, and a `while` loop bounded by a `float` that is `nan`,
/// negative, infinite or `1e12` and raises on its fourth turn. An iterable
/// evaluated after `out = []` is still evaluated once.
///
/// Requirement on the text: an unconditional append reserves, a filtered
/// comprehension does not.
#[test]
fn list_fill_capacity() -> TestResult {
    let program = verified_program("list_fill_capacity")?;
    for (function, expected) in [
        ("squares", true),
        ("headed", true),
        ("doubled", true),
        ("stepped", true),
        ("noted", true),
        ("counted", true),
        ("big", false),
    ] {
        let text = generated_fn(&program, function)?;
        ensure(
            text.contains("smelt_list_with_room(") == expected,
            format!("`{function}` should reserve: {expected}\n{text}"),
        )?;
    }
    Ok(())
}
