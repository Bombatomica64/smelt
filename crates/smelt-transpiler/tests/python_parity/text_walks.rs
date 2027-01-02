//! Loops over a `str`, its positions and its searches.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A Python `str` counts code points wherever it is walked, indexed, sliced or
/// searched: past an emoji, with a combining accent, from either end, and while
/// the loop rebinds the text or the character. No loop finds its character by
/// counting from the start of the text, which made it quadratic.
#[test]
fn text_walks() -> TestResult {
    let sources = verified_program("text_walks")?;
    ensure(
        !sources.contains(".chars().nth("),
        "a character should be read at a known offset, not counted to",
    )
}

/// Behaviour, against `CPython`: `split` and `rsplit` without a separator, over every kind
/// of whitespace and every limit.
#[test]
fn split_at_any_whitespace() -> TestResult {
    verified_program("split_at_any_whitespace").map(drop)
}
