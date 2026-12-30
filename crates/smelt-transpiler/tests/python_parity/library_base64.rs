//! Python Base64 operations against `CPython`.

use crate::common::TestResult;
use crate::verified_program;

/// Both alphabets, text and byte inputs, ignored noise and invalid padding.
#[test]
fn library_base64() -> TestResult {
    verified_program("library_base64").map(|_| ())
}
