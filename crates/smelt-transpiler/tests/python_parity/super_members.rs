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

/// Behaviour, against `CPython`: under `from __future__ import annotations` a
/// property has the type its function is annotated with: an optional union of
/// classes, a dictionary of lists, an optional integer.
///
/// Type preservation: no property answers a class named after its annotation.
#[test]
fn a_property_has_its_annotated_type() -> TestResult {
    let program = verified_program("property_types")?;
    ensure(
        program
            .contains("fn __smelt_get_names(&self) -> SmeltRecord<String, SmeltList<SmeltPyInt>>"),
        format!("`names` keeps its declared type:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a property with a setter keeps the annotated
/// type on both sides, also read through `super()`.
///
/// Type preservation: the setter takes the optional integer it declares.
#[test]
fn a_property_setter_has_its_annotated_type() -> TestResult {
    let program = verified_program("super_property_setters")?;
    ensure(
        program.contains("fn __smelt_set_size(&mut self, value: Option<SmeltPyInt>)")
            || program.contains("fn __smelt_set_size(&self, value: Option<SmeltPyInt>)"),
        format!("`size` is set at its declared type:\n{program}"),
    )
}
