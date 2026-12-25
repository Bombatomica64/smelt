//! The first argument of a `console` call, read as a format string.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `%s`, `%d`, `%i`, `%f`, `%j`, `%O`, `%o`, `%c` and
/// `%%` in a format written in the call, with every kind of argument; what is
/// no directive stays, what is left over follows; and every argument is
/// evaluated, in order, before the first is converted.
#[test]
fn console_format_written() -> TestResult {
    verified_program("console_format_written", &[]).map(drop)
}

/// Behaviour, against Node: the same directives in a format only the running
/// program knows, in a first argument that may be no string, and through
/// `console.log` held as a value.
#[test]
fn console_format_runtime() -> TestResult {
    verified_program("console_format_runtime", &[]).map(drop)
}
