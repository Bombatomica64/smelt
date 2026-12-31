//! Containers a program reads where they are: no copy stands for one, in a loop that
//! changes it or in a slot of an abstract collection.
use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: a loop over an `OrderedDict`, a `defaultdict`, a
/// `Counter` or a `deque` raises once it changed it, by the rule of each.
#[test]
fn loops_that_change_their_collection() -> TestResult {
    verified_program("collection_loops").map(drop)
}
