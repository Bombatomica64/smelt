//! Values bound at module level, whose type is read off their initializer.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `const s = new Stack<number>()` at module level is
/// read and called by functions with no annotation on `s`.
///
/// Type preservation, on the same source: the variable has the instance's type.
#[test]
fn inferred_class_instances() -> TestResult {
    let program = verified_program("inferred_class_instances", &[])?;
    ensure(
        program.contains("Stack<f64>") && program.contains("Pair<String, f64>"),
        format!("a module variable lost its type arguments:\n{program}"),
    )
}

/// Behaviour, against Node: `const E = Color` is the enum, read by member, by
/// number and by name.
#[test]
fn enum_values() -> TestResult {
    verified_program("enum_values", &[]).map(drop)
}

/// Behaviour, against Node: an object literal inside an entry of `new Map([..])`
/// or an item of `new Set([..])` is the record the type argument names.
///
/// Type preservation, on the same source: the map holds records.
#[test]
fn entry_literals() -> TestResult {
    let program = verified_program("entry_literals", &[])?;
    ensure(
        program.contains("SmeltMap<String, Item>") || program.contains("<String, Item"),
        format!("the map does not hold records:\n{program}"),
    )
}
