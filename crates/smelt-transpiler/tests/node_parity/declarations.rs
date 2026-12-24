//! Declarations without an initializer.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a `let x;` some path reads before assigning it is
/// `undefined` there, whether a branch, a `catch`, a closure, a stopped
/// generator or a later iteration reads it.
///
/// Emission, on the same source: a `let x;` every path assigns first is
/// declared once, without a value.
#[test]
fn overwritten_declarations() -> TestResult {
    let program = verified_program("overwritten_declarations", &[])?;
    for (function, local) in [
        ("overwritten", "end"),
        ("overwritten_by_calls", "label"),
        ("overwritten_by_calls", "size"),
        ("by_switch", "name"),
        ("awaited", "value"),
    ] {
        let text = generated_fn(&program, function)?;
        let declarations: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| {
                line.starts_with(&format!("let {local}:"))
                    || line.starts_with(&format!("let mut {local}:"))
            })
            .collect();
        ensure(
            matches!(declarations.as_slice(), [only] if !only.contains(" = ")),
            format!(
                "`{local}` of `{function}` is declared once, unassigned: {declarations:?}\n{text}"
            ),
        )?;
    }
    Ok(())
}
