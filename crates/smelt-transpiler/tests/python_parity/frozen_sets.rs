//! Python's `frozenset`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a frozen set is made of any iterable, reads and
/// compares as a set, gives new ones by its operators and methods, keys a dictionary,
/// and keeps its class and its hash in a value of no static type.
///
/// Type preservation: it holds the set of its members, and a parameter says so.
/// The set is the one of a program with a set of `T`, which `joined` has.
#[test]
fn frozen_sets() -> TestResult {
    let program = verified_program("frozen_sets")?;
    ensure(
        program.contains("fn merged(groups: &SmeltList<SmeltPyFrozenSet<SmeltJsSet<String>>>) -> SmeltPyFrozenSet<SmeltJsSet<String>>"),
        "a frozen set of `str` lost its type",
    )
}
