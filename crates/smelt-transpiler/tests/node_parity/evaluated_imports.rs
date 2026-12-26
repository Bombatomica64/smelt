//! Which modules an import evaluates, and when.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: modules run in the order of the imports that evaluate
/// them, however the imports are written: several on a line, without spaces,
/// beside a comment. One that only a type import or a type re-export names does
/// not run, and an import cycle through a type orders nothing. Import statements
/// in a template text are text.
///
/// Type preservation, on the same source: the types of the cycle are the declared
/// ones in both of its modules.
#[test]
fn evaluated_imports() -> TestResult {
    let program = verified_program(
        "evaluated_imports",
        &[
            "never.ts",
            "again.ts",
            "braces.ts",
            "log.ts",
            "effect.ts",
            "model.ts",
            "report.ts",
            "part.ts",
        ],
    )?;
    let main = generated_fn(&program, "main")?;
    ensure(
        !main.contains("__smelt_module_never") && !main.contains("__smelt_module_again"),
        format!("a module that only types are taken from runs:\n{main}"),
    )?;
    ensure(
        main.contains("let orders: SmeltList<Order>;")
            && main.contains("let r: Report;")
            && !main.contains("SmeltUnknown"),
        format!("a type of the cycle is not the declared one:\n{main}"),
    )
}
