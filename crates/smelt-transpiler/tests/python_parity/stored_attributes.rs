//! Attributes a class gives its instances by storing them in any method.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: an attribute first stored by a property's
/// setter or by an ordinary method is there from then on, and reading it
/// before raises the `AttributeError`.
///
/// Type preservation: it is a typed field, kept as an optional because the
/// constructor may leave it out.
#[test]
fn attributes_stored_outside_the_constructor() -> TestResult {
    let program = verified_program("attributes_stored_by_a_setter")?;
    ensure(
        program.contains("count: Option<smelt_runtime::PyInt>")
            || program.contains("count: Option<SmeltPyInt>"),
        "`count` should be an integer that may be missing",
    )?;
    let methods = verified_program("attributes_stored_by_methods")?;
    ensure(
        methods.contains("drawn: Shape"),
        "an attribute that takes a subclass too should be of the class",
    )?;
    verified_program("attributes_of_unannotated_values").map(drop)
}

/// Behaviour, against `CPython`: an attribute stored with values of several
/// types keeps each as it is, `None` among them.
#[test]
fn attributes_with_several_types() -> TestResult {
    let program = verified_program("attributes_with_several_types")?;
    ensure(
        !program.contains("last: SmeltUnknown"),
        "`last` should be an optional integer",
    )
}
