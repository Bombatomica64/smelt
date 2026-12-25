//! One record read at more than one value type.

use crate::common::TestResult;
use crate::verified_program;

/// A union of record types is one object, whichever arm it is written or read
/// at: every name of it sees an entry added, replaced or deleted through any
/// other, and its keys, `in`, spread, JSON and print follow. An entry read at
/// the arm it is not of throws a `TypeError`; asking for its key does not.
#[test]
fn record_unions() -> TestResult {
    verified_program("record_unions", &[]).map(drop)
}

/// The same object through names of type `any` and `unknown`.
#[test]
fn record_unions_untyped() -> TestResult {
    verified_program("record_unions_untyped", &[]).map(drop)
}

/// A record union among other arms, answered by one function and read by
/// casts and by narrowing, also after an earlier test left it and `undefined`.
#[test]
fn record_union_answers() -> TestResult {
    verified_program("record_union_answers", &[]).map(drop)
}

/// A record in a slot whose entries may be of more types stays that record,
/// under each name it had before.
#[test]
fn widened_records() -> TestResult {
    verified_program("widened_records", &[]).map(drop)
}

/// Record views in a generic function, of records keyed by property keys, and
/// inside a `Map` and a `Set`.
#[test]
fn record_views_generic() -> TestResult {
    verified_program("record_views_generic", &[]).map(drop)
}
