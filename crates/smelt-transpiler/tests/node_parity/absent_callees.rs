//! Calls of a function value the source asserts to be present.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `f!(x)` and `(f as F)(x)` of an absent function
/// throw a `TypeError` with Node's message, for a call's result, a local, a
/// parameter, a field, a private field and a record's entry, absent as `null`,
/// `undefined` or either. The arguments run first, and an enclosing `catch` and
/// `finally` see the error. A present function is called as usual.
///
/// Type preservation, on the same source: the callee keeps its own function
/// type, and no callback is made up to stand for the absent one.
#[test]
fn absent_asserted_callee() -> TestResult {
    let program = verified_program("absent_asserted_callee", &[])?;
    ensure(
        !program.contains("smelt_default_callback"),
        format!("an absent callee is replaced by a made-up callback:\n{program}"),
    )?;
    ensure(
        program.contains("smelt_throw_absent(\"pick(...) is not a function\")"),
        format!("the callee is tested where it is called:\n{program}"),
    )
}
