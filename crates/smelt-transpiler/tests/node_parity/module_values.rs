//! What a module body evaluates: a value nothing reads is not built, an effect
//! always runs.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: the calls, class instances, conversions and errors
/// in initializers nothing reads run once each, in source order.
///
/// Emission, on the same source: tables, regexes, symbols and numbers that no
/// statement of the module body reads are not built there.
#[test]
fn unread_module_values() -> TestResult {
    let program = verified_program("unread_module_values", &[])?;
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
                !program.contains(&binding),
                format!("`{binding}` builds a value nothing reads:\n{program}"),
            )?;
        }
    }
    Ok(())
}
