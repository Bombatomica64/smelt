//! Generic functions returning a union with a type parameter inside a container.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// `list[T | int]` returned at `T = float` keeps which of the two each element
/// is.
///
/// Rule: a generic union in a callee's return is the callee's enum at the
/// call's bindings wherever it sits, bare or inside a list, dict, tuple,
/// optional or future, and converts arm by arm there. The call used to demote
/// `T` to the erased carrier unless the union was the whole return, and
/// `grown(2.5, 3)` printed `[2, 3]`.
///
/// Requirements: `CPython`'s output for each container, for `T` bound to an
/// `int | float` and to optionals (the levels flatten), and for a caller that
/// swaps its own parameters; type preservation: `mixed` and `absent` convert
/// nothing to or from the erased carrier. Planted defects (2026-12-22, restored
/// after): only bare unions kept (`grown(2.5, 3)` prints `2`), and equal MIR
/// types taken for equal Rust types (`turned` does not compile).
#[test]
fn generic_union_containers() -> TestResult {
    let program = verified_program("generic_union_containers")?;
    for caller in ["mixed", "absent"] {
        let body = generated_fn(&program, caller)?;
        ensure(
            !body.contains("smelt_unknown") && !body.contains("SmeltUnknown::"),
            format!("`{caller}` keeps the union's arms typed:\n{body}"),
        )?;
    }
    ensure(
        program.contains("= grown(value, count);"),
        "a generic caller passes on the callee's own union as it is",
    )
}

/// The same rule through a future: `await one(2.5, 3, True)` of an
/// `async def one(..) -> T | int` is `2.5`, and so is an awaited list's
/// element. The bindings used to be dropped behind the future.
#[test]
fn generic_union_futures() -> TestResult {
    verified_program("generic_union_futures")?;
    Ok(())
}
