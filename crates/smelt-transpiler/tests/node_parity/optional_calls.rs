//! Optional calls (`f?.(..)`).

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: an optional call through a value typed
/// `(...args: any[]) => any` calls the function when it is present, and
/// otherwise answers `undefined` without evaluating an argument. Inside a
/// `try`, what the callee throws reaches the `catch`, for an erased callee, a
/// typed one, one that answers nothing and one whose answer may be absent.
///
/// Type preservation, on the same source: a callee with a typed signature is
/// called at its own type.
#[test]
fn optional_erased_callable() -> TestResult {
    let program = verified_program("optional_erased_callable", &[])?;
    ensure(
        program.contains(".map(|smelt_function| (smelt_function)("),
        format!("the typed optional callee is called at its own type:\n{program}"),
    )
}
