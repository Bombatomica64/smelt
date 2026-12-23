//! Lists created with room for what a counted loop pushes.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a list a loop fills holds the same elements
/// whatever count was computed before the loop. The bounds are `NaN`,
/// negative, fractional, infinite, `1e12` and `Number.MAX_VALUE`; the loop
/// throws on its fourth turn or breaks, over numbers and over a record of
/// seventeen fields; the bound, the source or the counter moves in the body;
/// and a bound that runs code (a call, a getter) runs it as often as in Node.
///
/// Requirement on the text: a push every turn makes reserves, and one under an
/// `if`, before a `break`, or bounded by code that runs does not.
#[test]
fn list_fill_capacity() -> TestResult {
    let program = verified_program("list_fill_capacity", &[])?;
    let reserves = |function: &str| -> TestResult<bool> {
        Ok(generated_fn(&program, function)?.contains("smelt_list_with_room("))
    };
    for filled in [
        "counted",
        "between",
        "down",
        "labels",
        "backwards",
        "row",
        "rows",
        "numbers_until_throw",
        "wide_until_throw",
        "long_row",
    ] {
        ensure(
            reserves(filled)?,
            format!("`{filled}` grows a list whose length is known:\n{program}"),
        )?;
    }
    for unknown in ["stops", "called_bound", "getter_bound"] {
        ensure(
            !reserves(unknown)?,
            format!("`{unknown}` reserves for a count it does not know:\n{program}"),
        )?;
    }
    Ok(())
}
