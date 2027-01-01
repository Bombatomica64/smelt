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

/// Behaviour, against Node: a first text that is a format when the program runs,
/// however it gets there.
#[test]
fn console_first_text() -> TestResult {
    verified_program("console_first_text", &[]).map(drop)
}

/// Behaviour, against Node, and shape: a first text that cannot hold a `%` is
/// printed as it is, and the program has no formatter.
#[test]
fn console_plain_text() -> TestResult {
    let program = verified_program("console_plain_text", &[])?;
    ensure(
        !program.contains("smelt_console_format"),
        "a first text without a percent sign must not be read as a format",
    )
}

/// Rule: a union or an optional a `console` call may format is read at its own type, and
/// only the member without a typed form is erased, when it is drawn.
///
/// Behaviour, against Node: a text that may be the format, a `Blob`, `null` and
/// `undefined`, printed, under directives and spread. Type preservation: the call matches
/// the union's members, so a text stays a `JsString`.
#[test]
fn console_format_unions() -> TestResult {
    let program = verified_program("console_format_unions", &[])?;
    ensure(
        program.contains("::M0(smelt_value) => SmeltFormatArg::Text(smelt_value)"),
        "a text in a union is given as text",
    )
}

/// Behaviour, against Node: a `Blob` and a `File` print their properties, alone, in a
/// list, an object and a `Map`, past the depth limit, over several lines, under every
/// directive and behind `any`. Type preservation: a typed one is not erased to be printed.
#[test]
fn console_blobs() -> TestResult {
    let program = verified_program("console_blobs", &[])?;
    ensure(
        !program.contains("SmeltInspectErased {"),
        "a blob is drawn at its own type",
    )
}

/// `Headers`, `URLSearchParams`, `FormData`, `Request` and `Response` print
/// what they hold, and a header keeps the name it was written with.
#[test]
fn console_host_objects() -> TestResult {
    verified_program("console_host_objects", &[]).map(drop)
}

/// Behaviour, against Node: what is stored under a symbol is printed after the other
/// properties, in a literal, a typed record, an instance, a list and inside another
/// object, and not where it is hidden. A symbol that an untyped view adds to a typed
/// object is the object's: another view reads it, and a merge keeps it.
#[test]
fn symbol_keys_printed() -> TestResult {
    verified_program("symbol_keys_printed", &[]).map(drop)
}
