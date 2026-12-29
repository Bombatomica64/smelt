//! Functions held by the fields of a generic class.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: a field `(value: T) => Promise<T[]>` answers at the
/// instance's `T`, and an instance at `any` calls the function it was built
/// with, whatever its parameter is.
#[test]
fn generic_function_fields() -> TestResult {
    verified_program("generic_function_fields", &[]).map(drop)
}
