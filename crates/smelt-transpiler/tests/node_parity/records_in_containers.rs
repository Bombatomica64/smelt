//! Records put into containers of a type with fewer properties.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: the record a set, a tuple, a dictionary, a map or a
/// list takes at a narrower type is the object the program put in: writes through
/// either name reach both, and a set finds it.
///
/// Type preservation, on the same source: no container erases what it holds.
#[test]
fn a_record_in_a_container_is_the_same_object() -> TestResult {
    let program = verified_program("records_in_containers", &[])?;
    for container in [
        "SmeltJsSet<MemberSlot>",
        "SmeltJsMap<JsString, KeyedSlot>",
        "(PairSlot, f64)",
    ] {
        ensure(
            program.contains(container),
            format!("expected `{container}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}
