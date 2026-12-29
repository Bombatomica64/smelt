//! Python primitive lock operations against `CPython`.

use crate::common::TestResult;
use crate::verified_program;

/// Aliases observe the same state and exception exits release the lock.
#[test]
fn library_lock() -> TestResult {
    verified_program("library_lock").map(|_| ())
}
