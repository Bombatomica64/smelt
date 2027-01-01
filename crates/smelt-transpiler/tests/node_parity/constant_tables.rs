//! Module tables that are only asked for a key.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a dictionary, a `Map` and a `Set` that nothing changes answer
/// every key as the container does, `-0`, `NaN`, a fraction and a lone surrogate among
/// them, in a function, a method and a closure. A table that is written, walked through or
/// has another name is still one object.
///
/// Shape, on the same source: the first ones are a `match`, and the others keep their cell.
#[test]
fn constant_tables() -> TestResult {
    let program = verified_program("constant_tables", &[])?;
    for name in [
        "PRECEDENCE",
        "STATUS",
        "KEYWORDS",
        "CODES",
        "FLAGS",
        "PLAIN",
        "NAMES",
        "NUMERALS",
    ] {
        ensure(
            program.contains(&format!("struct SmeltTable_SMELT_IDENTITY__{name}_"))
                || program.contains(&format!("struct SmeltTable_{name}_")),
            format!("`{name}` is no table"),
        )?;
    }
    for name in ["COUNTED", "LISTED", "ALIASED", "LOUD", "HALVES"] {
        ensure(
            !program.contains(&format!("struct SmeltTable_SMELT_IDENTITY__{name}_"))
                && !program.contains(&format!("struct SmeltTable_{name}_")),
            format!("`{name}` is a table, but it is more than asked"),
        )?;
    }
    Ok(())
}
