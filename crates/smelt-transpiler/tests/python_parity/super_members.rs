//! Members of the class above, read and called through `super()`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `super().prop` runs the property of the class
/// above on `self`, at two levels, from a property and from a method, beside
/// `super().method()`.
///
/// Type preservation: the property keeps its declared type through `super()`.
#[test]
fn super_runs_the_property_of_the_class_above() -> TestResult {
    let program = verified_program("super_properties")?;
    ensure(
        !program.contains("smelt_get_unknown_field(&self"),
        format!("no property is looked up on an erased object:\n{program}"),
    )
}
