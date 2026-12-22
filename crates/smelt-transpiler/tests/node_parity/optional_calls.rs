//! Optional calls (`f?.(..)`).

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// An optional call through a value typed `(...args: any[]) => any` calls the
/// function when it is present, and otherwise answers `undefined` without
/// evaluating an argument. Main called the `SmeltErasedFunction` as a Rust
/// function, which does not compile (E0618).
///
/// Type preservation: a callee with a typed signature keeps its typed call.
#[test]
fn optional_erased_callable() -> TestResult {
    let program = verified_program("optional_erased_callable", &[])?;
    ensure(
        program.contains(".map(|smelt_function| (smelt_function)("),
        format!("the typed optional callee is called at its own type:\n{program}"),
    )
}
