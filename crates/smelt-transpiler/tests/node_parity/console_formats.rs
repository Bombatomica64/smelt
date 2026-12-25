//! The first argument of a `console` call, read as a format string.

use crate::common::{TestResult, ensure};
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

/// Behaviour, against Node, and shape: over arguments that have a type each
/// directive is answered at that type, `%j` and the conversions of `%s` and `%d`
/// included, so the program holds no untyped value.
#[test]
fn console_format_typed() -> TestResult {
    let program = verified_program("console_format_typed", &[])?;
    ensure(
        !program.contains("SmeltUnknown"),
        "a typed argument of a formatted console call must keep its type",
    )
}

/// Behaviour, against Node: `toJSON` with its key, getters, cycles, a bigint in
/// `%j`, `[Symbol.toPrimitive]`, and dates, maps and sets as arguments.
#[test]
fn console_format_objects() -> TestResult {
    verified_program("console_format_objects", &[]).map(drop)
}

/// Behaviour, against Node: `console.log(...items)` prints every item, of lists,
/// tuples, sets, maps and strings, and the first may be the format.
#[test]
fn console_spread() -> TestResult {
    verified_program("console_spread", &[]).map(drop)
}

/// Behaviour, against Node: a bigint under `%j` throws where every argument is a
/// primitive, so that no object is printed.
#[test]
fn console_format_bigint() -> TestResult {
    verified_program("console_format_bigint", &[]).map(drop)
}
