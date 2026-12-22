//! Generic functions that read an optional `T` a presence test narrowed.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: every shape a presence test takes (`=== null`,
/// `=== undefined`, `== null`, `!v`, `&&`, `||`, an early return, a throw, a
/// `continue`), the caller's object handed back, a `T` that itself holds
/// `null` or `undefined`, and an absent value that is asserted (`v!`, `v as
/// T`) and goes on unchanged.
///
/// Type preservation, on the same source: a function whose reads are all
/// proven is emitted generic. One that asserts keeps the erased carrier, the
/// only place its absent value fits.
#[test]
fn narrowed_optional_generics() -> TestResult {
    let program = verified_program("narrowed_optional_generics", &[])?;
    for name in [
        "or_else",
        "early",
        "loose",
        "both",
        "either",
        "truthy",
        "must",
        "each",
        "first_present",
    ] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}<T: ")),
            format!("`{name}` lost its type parameter:\n{program}"),
        )?;
    }
    for name in ["assert_present", "assert_given"] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}(v: Option<SmeltUnknown>)")),
            format!("`{name}` cannot hand an absent value on:\n{program}"),
        )?;
    }
    Ok(())
}
