//! One list seen at two element types.

use crate::common::TestResult;
use crate::verify_python_parity;

/// A `list[int]` put in a `list[list[int]]` by a generic function stays the
/// caller's list: a later `append` shows through both.
#[test]
fn nested_list_through_generic() -> TestResult {
    verify_python_parity("nested_list_through_generic")
}
