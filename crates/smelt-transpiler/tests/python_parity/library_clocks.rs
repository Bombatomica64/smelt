//! Python clocks and callable defaults against `CPython`.

use crate::common::TestResult;
use crate::verified_program;

/// Wall time, elapsed time and replacement callbacks for functions and constructors.
#[test]
fn library_clocks() -> TestResult {
    verified_program("library_clocks").map(|_| ())
}
