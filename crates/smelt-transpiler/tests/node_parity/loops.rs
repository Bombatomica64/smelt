//! What a loop evaluates once.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `for...of`, `for...in` and `forEach` walk the value
/// their operand had when the loop began. A body that assigns the variable
/// something else (at any depth, in a condition, through destructuring, in a
/// `catch`) does not change what is walked, over arrays, tuples, strings, maps,
/// sets, their iterators and typed arrays; an element pushed to that same array
/// is still visited. The loop used to index the variable, so
/// `for (const x of xs) { xs = [100]; .. }` stopped after one turn.
///
/// Type preservation, on the same source: the held value is the list itself,
/// at its own type, and a loop that leaves its variable alone (`levels`, whose
/// `level` is assigned after the inner loop) indexes it with no temporary.
#[test]
fn loop_holds_its_iterable() -> TestResult {
    let program = verified_program("loop_holds_its_iterable", &[])?;
    let body = |name: &str| {
        program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .map_or("", |(body, _)| body)
    };
    ensure(
        body("list").contains(": Vec<f64> = xs;"),
        format!("the held list is not the variable's own:\n{program}"),
    )?;
    ensure(
        body("levels").contains("= level.len();") && !body("levels").contains("= level;"),
        format!("a loop that never writes its variable holds a copy:\n{program}"),
    )
}
