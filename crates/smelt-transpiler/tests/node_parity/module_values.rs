//! What a module body evaluates: a value nothing reads is not built, an effect
//! always runs.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: the calls, class instances, conversions and errors
/// in initializers nothing reads run once each, in source order.
///
/// Emission, on the same source: tables, regexes, symbols and numbers that no
/// statement of the module body reads are not built there.
#[test]
fn unread_module_values() -> TestResult {
    let program = verified_program("unread_module_values", &[])?;
    let module_body = generated_fn(&program, "main")?;
    for name in [
        "limit",
        "half",
        "names",
        "escapes",
        "digits",
        "counted",
        "mark",
        "unused_numbers",
        "unused_nested",
        "unused_map",
        "unused_set",
        "unused_text",
        "unused_arrow",
    ] {
        for binding in [format!("let {name}:"), format!("let {name} =")] {
            ensure(
                !module_body.contains(&binding),
                format!("`{binding}` builds a value nothing reads:\n{module_body}"),
            )?;
        }
    }
    Ok(())
}
