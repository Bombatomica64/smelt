//! What a module body evaluates: a value nothing reads is not built, an effect
//! always runs.

use crate::common::TestResult;
use crate::verify_python_parity;

/// Behaviour, against `CPython`: the calls and the exceptions in assignments
/// nothing reads run once each, in source order.
#[test]
fn unread_module_values() -> TestResult {
    verify_python_parity("unread_module_values")
}
