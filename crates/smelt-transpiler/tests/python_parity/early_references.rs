//! Which objects carry the cycle collector (`docs/design/memory.md` §6).

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: objects whose attributes only `__init__`
/// stores, and objects that form cycles, keep their values while collections
/// run. Only the second kind carries the collector.
#[test]
fn an_object_built_once_carries_no_collector() -> TestResult {
    let program = verified_program("early_and_late_references")?;
    for (record, traced) in [("Tree", false), ("Shape", false), ("Person", true)] {
        ensure(
            program.contains(&format!("impl SmeltCcTrace for {record}Inner")) == traced,
            format!("`{record}` is traced: expected {traced}"),
        )?;
    }
    Ok(())
}
