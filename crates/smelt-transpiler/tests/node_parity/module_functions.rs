//! Functions held by the bindings of a module: arrows and function expressions
//! called above their declaration, and values another expression made.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: each prints and throws what Node does. One module per
/// form, and two that import each other's arrow. Types: the arrows of the cycle are
/// plain functions with their declared types.
#[test]
fn module_functions_match_node() -> TestResult {
    let program = verified_program(
        "module_functions",
        &[
            "ahead.ts",
            "bindings.ts",
            "blocks.ts",
            "constants.ts",
            "cycles.ts",
            "early.ts",
            "expressions.ts",
            "forms.ts",
            "held.ts",
            "inferred.ts",
            "later.ts",
            "made.ts",
            "ping.ts",
            "pong.ts",
            "receivers.ts",
            "self_named.ts",
            "taken.ts",
            "unions.ts",
            "wrapped.ts",
            "writes.ts",
        ],
    )?;
    // Recursion through an import cycle is a call of a plain function.
    let serve = generated_fn(&program, "serve")?;
    ensure(
        serve.contains("n: f64) -> JsString") && serve.contains("rally("),
        format!("an exported arrow of a cycle is not a function:\n{serve}"),
    )
}
