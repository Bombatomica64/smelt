//! What a loop evaluates once.

use crate::common::TestResult;
use crate::verify_python_parity;

/// `for` walks the value its iterable had when the loop began: rebinding the
/// name in the body, or as the loop's own target (`for s in s:`), does not
/// change what is walked, over lists, strings, dictionaries, sets, `enumerate`
/// and `items()`. An `append` or `+=` on that same list is still visited.
#[test]
fn loop_holds_its_iterable() -> TestResult {
    verify_python_parity("loop_holds_its_iterable")
}
