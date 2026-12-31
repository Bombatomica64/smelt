//! Python request targets and query strings against `CPython`.

use crate::common::TestResult;
use crate::verified_program;

/// Exercise stored and temporary parse results, duplicate keys and invalid inputs.
#[test]
fn library_urls() -> TestResult {
    verified_program("library_urls").map(|_| ())
}
