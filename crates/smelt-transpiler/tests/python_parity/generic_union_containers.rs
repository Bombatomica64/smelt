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

/// A function over a type parameter as one arm of a union (`int |
/// Callable[[T], bool]`), called, raising, and put in an `object` slot, where
/// it is still the same function.
///
/// Rule: a stored function takes a type parameter by reference, and one
/// implementation for each way of passing the parameters puts such functions
/// in a dynamic slot. The adapter that passes a reference is the function it
/// was made from.
///
/// Requirements: `CPython`'s output; type preservation: `pick` and `merge` are
/// generic, and `merge` has no copy for the types of a call. Planted defects
/// (2026-12-26, restored after): no implementation for the functions that take
/// a reference (the program does not compile), and the address of the adapter
/// as the identity (`same[2] is long` answers `False`).
#[test]
fn union_arm_functions() -> TestResult {
    let program = verified_program("union_arm_functions")?;
    for name in ["pick", "merge"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is one generic function"),
        )?;
    }
    ensure(
        !program.contains("fn merge_"),
        "`merge` is lowered once for every type",
    )
}
