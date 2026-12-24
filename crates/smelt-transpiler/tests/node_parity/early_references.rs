//! Which records carry the cycle collector (`docs/design/memory.md` §6).

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: a record whose references are stored before anything points to it is on
/// no cycle and carries no collector; one written later does.
///
/// Behaviour, against Node: both kinds keep their values while collections run
/// over thousands of dropped cycles, a tree shared by a live and a dead record
/// included. `tests/runtime_tiers/cycle_collection_runtime.rs` measures that the
/// cycles are freed.
#[test]
fn a_record_built_once_carries_no_collector() -> TestResult {
    let program = verified_program("early_and_late_references", &[])?;
    for (record, traced) in [
        ("Tree", false),
        ("Item", false),
        ("Shape", false),
        ("Named", false),
        ("Person", true),
        ("Ring", true),
        ("Echo", true),
    ] {
        ensure(
            program.contains(&format!("impl SmeltCcTrace for {record}Inner")) == traced,
            format!("`{record}` is traced: expected {traced}"),
        )?;
    }
    Ok(())
}
