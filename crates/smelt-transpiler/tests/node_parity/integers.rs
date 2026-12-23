//! `number`s that the generated Rust holds as integers.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `%`, `*`, shifts, bit operators and
/// `Math.floor(a / b)` at -0, 2^31, 2^32 and 2^53, with negative operands, past
/// 2^53, and with values from `any`, `JSON.parse` and a list with a gap.
///
/// Type preservation, on the same source: private functions take the integers
/// all their calls give, and an exported one keeps `f64`.
#[test]
fn integer_arithmetic() -> TestResult {
    let program = verified_program("integer_arithmetic", &[])?;
    let signature = |name: &str| {
        program
            .lines()
            .find(|line| line.contains(&format!("fn {name}(")))
            .unwrap_or_default()
            .to_owned()
    };
    for (name, expected) in [
        ("cell", "width: usize, y: i64, x: i64"),
        ("digits", "n: usize"),
        ("half", "value: f64"),
        ("thirds", "n: f64"),
        ("wrap_index", "index: f64, size: f64"),
    ] {
        let found = signature(name);
        ensure(
            found.contains(expected),
            format!("expected `{name}({expected})`, found `{found}` in:\n{program}"),
        )?;
    }
    Ok(())
}
