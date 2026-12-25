//! Members a string, a number, an array or a function has, read through a record type.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `.length`, `.toUpperCase()` and `.toFixed()` of an
/// erased or typed value through a named, an inline and an optional type, at a
/// binding, a destructuring, a parameter, a generic bound and a list element;
/// `null` and `undefined` throw, and an object stays the object itself.
///
/// Rule: a typed string's `length` is read directly, without the erased carrier.
#[test]
fn a_record_type_reads_the_members_of_any_value() -> TestResult {
    let program = verified_program("builtin_members_through_records", &[])?;
    ensure(
        !program.contains("SmeltUnknown::String(word"),
        format!("a typed string is not erased to read its length:\n{program}"),
    )
}
