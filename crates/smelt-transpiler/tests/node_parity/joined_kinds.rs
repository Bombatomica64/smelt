//! What a join of values of several types answers, and what a collection takes.

use crate::common::TestResult;
use crate::verify_node_parity;

/// Behaviour, against Node: `w ?? (up ? record : 7)` answers every kind of value
/// its arms hold. The join kept the type of its left side, so the number did not
/// fit and the Rust did not compile.
#[test]
fn joined_kinds() -> TestResult {
    verify_node_parity("joined_kinds")
}

/// Behaviour, against Node: the parts of an entry given to `new Map` are taken as
/// `map.set` takes them. A class instance beside an interface key was refused.
#[test]
fn map_entry_parts() -> TestResult {
    verify_node_parity("map_entry_parts")
}
