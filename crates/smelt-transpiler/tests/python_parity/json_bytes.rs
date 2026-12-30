//! Python JSON documents supplied as bytes.

use crate::common::TestResult;
use crate::verified_program;

/// Exercise encoding detection, typed decoding and errors at original byte offsets.
#[test]
fn json_bytes() -> TestResult {
    verified_program("json_bytes").map(|_| ())
}
