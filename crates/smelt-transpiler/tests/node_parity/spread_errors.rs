//! Instances of classes that extend a host class, as objects.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: a spread, `Object.keys` and `JSON.stringify` of an
/// error see its own enumerable properties and not `message`, `stack` or
/// `cause`, while an untyped view of it is still an `Error`.
#[test]
fn spread_errors() -> TestResult {
    verified_program("spread_errors", &[]).map(drop)
}
