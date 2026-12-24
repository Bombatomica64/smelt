//! An `int` looked up in a dict whose keys are `float`s.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Python compares an `int` with a `float` by exact value, so `2**53 + 1` does
/// not find the key `2.0**53` it would round to.
#[test]
fn an_int_finds_the_float_key_it_equals() -> TestResult {
    let sources = verified_program("float_dict_keys")?;
    ensure(
        !sources.contains(".to_f64_lossy()).cloned()") && sources.contains(".exact_f64()"),
        "a key is rounded before it is looked up",
    )
}
