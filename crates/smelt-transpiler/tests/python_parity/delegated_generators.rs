//! `yield from` and what ends the generator around it.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `close()`, `throw()` and `send()` reach the
/// generator that `yield from` delegates to, and then the `except` and `finally`
/// around it; the expression is what that one returned, whatever the return type
/// of the one around it. A generator ended by an exception is done afterwards.
///
/// On the same source: every step moves at its own types, so the program is
/// built without the untyped runtime.
#[test]
fn delegated_generators() -> TestResult {
    let program = verified_program("delegated_generators")?;
    ensure(
        !program.contains("enum SmeltUnknown"),
        "a delegation between typed generators is erased",
    )
}
