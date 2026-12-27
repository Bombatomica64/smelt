//! The keys a `Map` finds an entry by.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `set`, `get`, `has` and `delete` on a map whose key
/// is a union, with a key of one arm and with one of the union, and inside a
/// `try`, in a closure too. A store was left out, and a removal found nothing,
/// where the key's own type was not exactly the map's.
#[test]
fn map_keys_of_a_union() -> TestResult {
    verified_program("map_keys_of_a_union", &[]).map(|_| ())
}
