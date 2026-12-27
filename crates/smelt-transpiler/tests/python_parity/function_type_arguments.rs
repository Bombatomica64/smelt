//! Generic classes given a function type.

use crate::common::TestResult;
use crate::verified_program;

/// Rule (#706): a class instantiated at a `Callable` holds the erased value there.
///
/// Behaviour, against `CPython`: functions put in come back as the same functions,
/// through a method, a callback and a subclass; `None` stays `None`.
#[test]
fn a_class_holds_functions() -> TestResult {
    verified_program("function_type_arguments")?;
    Ok(())
}
