//! Python calendar operations against `CPython`.

use crate::common::TestResult;
use crate::verified_program;

/// Calendar arithmetic across leap day, ISO weeks and exceptions from
/// invalid dates and missing IANA time zones.
#[test]
fn library_calendar() -> TestResult {
    verified_program("library_calendar").map(|_| ())
}

/// Convert both sides of the daylight-saving gap and fold back to UTC.
#[test]
fn library_timestamps() -> TestResult {
    verified_program("library_timestamps").map(|_| ())
}

/// Attaching or removing a zone keeps the wall time, including repeated hours.
#[test]
fn library_timezone() -> TestResult {
    verified_program("library_timezone").map(|_| ())
}
