//! Python primitive lock operations against `CPython`.

use crate::common::TestResult;
use crate::verified_program;

/// Aliases observe the same state and exception exits release the lock.
#[test]
fn library_lock() -> TestResult {
    verified_program("library_lock").map(|_| ())
}

/// Wait observes the shared flag and supports both polls and bounded waits.
#[test]
fn library_event() -> TestResult {
    verified_program("library_event").map(|_| ())
}

/// A program's Event can coexist with both qualified and aliased imports.
#[test]
fn library_class_names() -> TestResult {
    verified_program("library_class_names").map(|_| ())
}
