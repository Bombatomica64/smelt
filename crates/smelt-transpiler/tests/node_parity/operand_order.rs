//! What a write names, and when: its object and its key are evaluated before
//! the value.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a write and a call that changes its receiver use
/// the object and the key named before the value and the arguments run, over
/// lists, records, fields, maps, sets, module bindings and nested receivers,
/// whether the later write is an expression, a branch or a closure's.
/// `xs[i] = (i = 2, 7)` used to write `xs[2]`, and `xs.push((xs = [], 4))` to
/// push onto the new list.
///
/// Type preservation, on the same source: a write whose operands nothing later
/// writes (`plain`) copies none of them.
#[test]
fn assignment_order() -> TestResult {
    let program = verified_program("assignment_order", &[])?;
    let plain = generated_fn(&program, "plain")?;
    ensure(
        !plain.lines().any(|line| {
            line.contains("_smelt_tmp_") && (line.ends_with("= xs;") || line.ends_with("= i;"))
        }) && !plain.contains("xs.clone()"),
        format!("a write nothing disturbs holds a copy:\n{plain}"),
    )
}
