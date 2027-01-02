//! Variables and instances that start with nothing and are typed by what comes later.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `let x = null` that later holds a list or a text, and
/// `new Tree()` with no type argument within `Tree<T>` and where its type is declared.
///
/// Type preservation, on the same source: the variable has the type TypeScript evolves
/// for it.
#[test]
fn unannotated_starts() -> TestResult {
    let program = verified_program("unannotated_starts", &[])?;
    ensure(
        program.contains("fn word(c: bool) -> Option<JsString>"),
        "a variable that starts as `null` is not typed by what it holds",
    )
}
