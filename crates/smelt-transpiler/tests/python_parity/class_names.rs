//! Classes that several modules of a program declare under one name.
//!
//! Each program is a folder of `fixtures/python-modules`
//! (`class_methods_across_modules.rs`).

use super::class_methods_across_modules::verified_modules;
use crate::common::TestResult;

/// Behaviour, against `CPython`: ordinary classes, dataclasses, enums,
/// exceptions, protocols, typed dictionaries and private classes of one name in
/// two modules, each printed under the name it was written with.
///
/// Planted defect (2026-12-27, restored after): the classes keep their names,
/// which fails this test and the ones below.
#[test]
fn classes_of_one_name() -> TestResult {
    verified_modules("classes_of_one_name")
}

/// Behaviour, against `CPython`: such classes through a package, a star import,
/// an alias, quoted types, a parameter of the class's name, and as decorators.
#[test]
fn classes_of_one_name_in_a_package() -> TestResult {
    verified_modules("classes_of_one_name_in_a_package")
}

/// Behaviour, against `CPython`: `type`, `isinstance`, `except` and `repr` tell
/// two classes of one name apart.
#[test]
fn classes_of_one_name_told_apart() -> TestResult {
    verified_modules("classes_of_one_name_told_apart")
}

/// Behaviour, against `CPython`: a class below one that is imported under
/// another name has its fields and methods, and is below it at run time.
#[test]
fn a_base_under_another_name() -> TestResult {
    verified_modules("a_base_under_another_name")
}

/// Behaviour, against `CPython`: a class named as a builtin exception is another
/// class than the builtin one, for `except`, `isinstance` and `type`.
#[test]
fn a_class_named_as_a_builtin_error() -> TestResult {
    verified_modules("a_class_named_as_a_builtin_error")
}

/// Behaviour, against `CPython`: `type(value).__name__` of a value that is one
/// of several types, which was refused.
#[test]
fn the_class_of_a_union() -> TestResult {
    crate::verified_program("the_class_of_a_union").map(drop)
}

/// Behaviour, against `CPython`: `Key = Point` is the class in annotations, calls, tests,
/// bases and `except`, and a name of its own where a scope binds it again.
#[test]
fn second_names_of_classes() -> TestResult {
    crate::verified_program("second_names_of_classes").map(drop)
}

/// The same of a name that another module gives a class.
#[test]
fn second_names_of_imported_classes() -> TestResult {
    verified_modules("second_names_of_imported_classes")
}
