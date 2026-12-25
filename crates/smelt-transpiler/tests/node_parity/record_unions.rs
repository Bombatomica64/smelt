//! One record read at more than one value type.

use crate::common::TestResult;
use crate::{verified_program, verify_decided_difference};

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

/// A read at an arm the record does not hold throws inside the `try` around it:
/// by key, by a computed key, in a condition, and of every entry at once.
#[test]
fn record_union_caught_reads() -> TestResult {
    verified_program("record_union_caught_reads", &[]).map(drop)
}

/// The object is the same one out of a class, a list, a record or a promise.
#[test]
fn record_views_held() -> TestResult {
    verified_program("record_views_held", &[]).map(drop)
}

/// The entry of another type, which Node hands out as it is, throws where the
/// narrow type is needed; printing it, its JSON and its key do not need it. An
/// `undefined` reads as an entry that is not there.
#[test]
fn record_view_misfits() -> TestResult {
    verify_decided_difference("record_view_misfits")
}

/// An `any` name taken before the record is widened is a name of it still.
#[test]
fn widened_records_untyped() -> TestResult {
    verified_program("widened_records_untyped", &[]).map(drop)
}

/// A widened record is frozen under each of its names, and its symbol keys are
/// listed without a read of their values.
#[test]
fn widened_record_states() -> TestResult {
    verified_program("widened_record_states", &[]).map(drop)
}

/// A call inside `r[k] += f(r)`, `r[k] ??= f(r)` or `(r[k] ??= []).push(f(r))`
/// widens the record whose entry is being updated.
#[test]
fn record_widened_in_updates() -> TestResult {
    verified_program("record_widened_in_updates", &[]).map(drop)
}

/// A loop over a record that its body widens goes on over the keys it had.
#[test]
fn record_widened_in_loops() -> TestResult {
    verified_program("record_widened_in_loops", &[]).map(drop)
}

/// A record widened twice, in either order of the types, with an `any` name of
/// each step.
#[test]
fn records_widened_twice() -> TestResult {
    verified_program("records_widened_twice", &[]).map(drop)
}

/// The same in a program without a value of no static type.
#[test]
fn records_widened_typed() -> TestResult {
    verified_program("records_widened_typed", &[]).map(drop)
}

/// Freezing or sealing the narrow name after the widening stops the writes
/// through both names.
#[test]
fn widened_record_frozen() -> TestResult {
    verified_program("widened_record_frozen", &[]).map(drop)
}

/// A record read at types of which none has the values of the others is still
/// one object: the storage has the values of all of them.
#[test]
fn record_incomparable_types() -> TestResult {
    verified_program("record_incomparable_types", &[]).map(drop)
}

/// The same in a program without a value of no static type.
#[test]
fn record_incomparable_typed() -> TestResult {
    verified_program("record_incomparable_typed", &[]).map(drop)
}

/// A function among those values does not stop the record from being shown.
#[test]
fn record_storage_with_functions() -> TestResult {
    verified_program("record_storage_with_functions", &[]).map(drop)
}
