//! Members of the class above, read and called through `super()`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `super().prop` runs the property of the class
/// above on `self`, at two levels, from a property and from a method, beside
/// `super().method()`.
///
/// Type preservation: the property's body is a method of the subclass, called
/// on `self`, and answers its declared type.
#[test]
fn super_runs_the_property_of_the_class_above() -> TestResult {
    let program = verified_program("super_properties")?;
    for expected in [
        "let _smelt_tmp_1: String = self.__smelt_super_Deep___smelt_get_label();",
        "let _smelt_tmp_1: SmeltPyInt = self.__smelt_super_Sub___smelt_get_size();",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}
