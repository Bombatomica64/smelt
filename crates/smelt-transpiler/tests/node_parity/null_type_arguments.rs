//! A generic body observes which absent value its type argument holds.

use crate::common::TestResult;
use crate::verified_program;

/// `null` in a `number | null` a generic function or class is instantiated at
/// stays `null` where the body observes it: `=== null`, `String`, `typeof`,
/// `JSON.stringify`, `console.log`, also after the body forwards its `T`.
#[test]
fn null_type_argument() -> TestResult {
    verified_program("null_type_argument", &[]).map(drop)
}

/// The same for the elements a callback of the generic function takes.
#[test]
fn null_type_argument_callback() -> TestResult {
    verified_program("null_type_argument_callback", &[]).map(drop)
}

/// The same with the callback optional.
#[test]
fn null_type_argument_optional_callback() -> TestResult {
    verified_program("null_type_argument_optional_callback", &[]).map(drop)
}
