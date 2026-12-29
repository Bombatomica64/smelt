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

/// A rest and an async function field, called through the untyped value a
/// generic function made of its record.
#[test]
fn erased_records_keep_rest_and_async_fields() -> TestResult {
    verified_program("erased_rest_and_async_fields", &[]).map(drop)
}
