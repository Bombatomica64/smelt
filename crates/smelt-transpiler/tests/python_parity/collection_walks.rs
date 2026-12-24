//! Loops over a `dict` or `set` that the loop itself changes.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a loop over a `dict`, a view or a `set` raises
/// `RuntimeError` at the step after its size changed, however it changed (a
/// statement, a method, a callback, an alias), also in comprehensions and
/// generator expressions; a loop over a copy does not.
///
/// Signature preservation, on the same source: a loop that only fills
/// collections of its own keeps no check, so its function returns no `Result`.
#[test]
fn collections_changed_in_loops() -> TestResult {
    let program = verified_program("collections_changed_in_loops")?;
    ensure(
        program
            .lines()
            .any(|line| line.contains("fn inverted(") && !line.contains("Result<")),
        format!("`inverted` cannot resize what it walks:\n{program}"),
    )
}
