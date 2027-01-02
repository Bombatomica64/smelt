//! The bounds of a slice and of `index`, given, left out or `None`.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: a bound of type `int | None` is open where it is `None`,
/// read, assigned and deleted, in lists, `str` and ranges.
#[test]
fn open_slice_bounds() -> TestResult {
    verified_program("open_slice_bounds").map(drop)
}

/// Behaviour, against `CPython`: `index(x, start, stop)` of lists and tuples, with
/// negative bounds, bounds past the end and the message where `x` is not there.
#[test]
fn index_between_bounds() -> TestResult {
    verified_program("index_between_bounds").map(drop)
}
