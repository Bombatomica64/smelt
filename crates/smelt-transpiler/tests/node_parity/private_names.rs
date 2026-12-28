//! Private names that a class and one it extends both declare.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `#id` of a class and of its base are two members of
/// one instance, whether fields, methods, accessors or statics, and a method
/// reads the one of the class body it stands in.
#[test]
fn shared_private_names() -> TestResult {
    verified_program("shared_private_names", &[]).map(drop)
}
