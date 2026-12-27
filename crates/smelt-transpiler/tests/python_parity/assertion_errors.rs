//! What a failed `assert` raises.

use crate::common::TestResult;
use crate::verified_program;

/// Rule: `assert test, message` is `if not test: raise AssertionError(message)`.
///
/// Behaviour, against `CPython`: `str`, `repr` and `args` of the error for a
/// message of every kind of value, a bare `T` too, and for none. The message is
/// evaluated only where the test fails. `except AssertionError` catches it and
/// `except ValueError` does not. Before, the message itself was thrown, which a
/// handler saw as an `Exception`.
#[test]
fn a_failed_assert_raises_an_assertion_error() -> TestResult {
    verified_program("assertion_errors")?;
    Ok(())
}
