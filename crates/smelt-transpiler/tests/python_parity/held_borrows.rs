//! Fields of shared objects used where they are.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: an operation on an attribute finds the value
/// it held when it was read, also where the argument gives the object another
/// list, where `in` runs an `__eq__` that does, and where an object goes into
/// its own list.
#[test]
fn field_used_in_place() -> TestResult {
    verified_program("field_used_in_place").map(drop)
}
