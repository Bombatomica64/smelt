//! Python gzip streams against `CPython`.

use crate::common::TestResult;
use crate::verified_program;

/// Empty, concatenated and padded members, damaged input and short reads.
#[test]
fn gzip_members() -> TestResult {
    verified_program("gzip_members").map(|_| ())
}
