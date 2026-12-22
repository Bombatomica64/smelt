//! How each path leaves a body whose continuation is written once.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a `try` body that ends by starting the enclosing
/// loop's next iteration does not run the `catch` written after it. The body
/// ends with a `for`, a `while`, a `for..of` or a `do..while`, leaves by a
/// labelled `continue` or `break`, has a `finally`, is nested in another `try`,
/// or belongs to a closure or an async function, and every shape is also run
/// with a call that does throw.
///
/// Layout, on the same source: the `catch` is the shared labelled one, so the
/// program does reach the text this is about.
#[test]
fn try_body_ends_with_loop() -> TestResult {
    let program = verified_program("try_body_ends_with_loop", &[])?;
    ensure(
        program.contains("'smelt_try_"),
        format!("the `catch` blocks several calls share are written once:\n{program}"),
    )
}
