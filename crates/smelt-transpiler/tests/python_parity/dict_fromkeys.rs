//! `dict.fromkeys`, and containers of `None` that are given values later.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: the keys are read once, before the value, and
/// every key holds the same value, so a list given for all is shared. A name or
/// an attribute first given only `None`s holds what the program stores in it
/// later too, whether a display, a comprehension or `fromkeys` made it.
///
/// On the same source: those types come from what is stored, not from `Any`.
#[test]
fn dict_fromkeys() -> TestResult {
    let program = verified_program("dict_fromkeys")?;
    for field in [
        "last: SmeltRecord<String, Option<SmeltPyInt>>",
        "seen: SmeltRecord<String, Option<String>>",
    ] {
        ensure(
            program.contains(field),
            format!("the class has no field `{field}`"),
        )?;
    }
    Ok(())
}
