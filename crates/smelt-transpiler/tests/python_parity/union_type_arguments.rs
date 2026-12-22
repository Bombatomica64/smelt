//! Generic functions called with a value of a union type.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// A generic called with an `int | float` keeps which of the two it holds.
///
/// Rule: a type argument that is a union is erased exactly when the union is
/// (`union_storage::union_is_concrete`). `int | float` is a generated enum, so
/// `T` is instantiated at it. Treated as erased, the value crossed as
/// `SmeltUnknown::Number`, which an `int` and a `float` both become, and came
/// back as the first numeric arm: `same(2.5)` printed `2` and `same(3.0)`
/// printed `3`.
///
/// Requirements: `CPython`'s output through a direct call, a bounded
/// parameter, a list, a dict, a tuple, a set and an optional union; type
/// preservation: the caller converts no argument or result to or from the
/// erased carrier. Planted defect (2026-12-22, restored after): a predicate
/// answering "erased" for every union fails this test.
#[test]
fn union_type_arguments() -> TestResult {
    let program = verified_program("union_type_arguments")?;
    for caller in ["numbers", "maybe", "mixed"] {
        let body = generated_fn(&program, caller)?;
        ensure(
            !body.contains("smelt_unknown"),
            format!("`{caller}` passes its union without erasing it:\n{body}"),
        )?;
    }
    Ok(())
}
