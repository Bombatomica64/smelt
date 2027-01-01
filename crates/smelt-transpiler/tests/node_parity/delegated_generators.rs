//! `yield*` and what ends the generator around it.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `return(v)` and `throw(e)` reach what `yield*`
/// delegates to, a generator, a hand-written iterator, a collection or a union
/// of them, and then the `catch` and `finally` around the `yield*`. A `v` the
/// delegate's return type does not hold still is what the generator returns,
/// and a generator ended by a throw is done afterwards.
#[test]
fn delegated_generator_ends() -> TestResult {
    verified_program("delegated_generator_ends", &[]).map(drop)
}

/// Behaviour, against Node: a generator or an iterable instance beside an array
/// in `?:`, `??` and `||` is still that, neither an array nor already read.
#[test]
fn iterables_beside_arrays() -> TestResult {
    verified_program("iterables_beside_arrays", &[]).map(drop)
}
