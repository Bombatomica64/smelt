//! Classes defined in the body of another class.
//!
//! Such a class is known by its path, `Outer.Inner`: the bare `Inner` that the
//! type checker shows names nothing outside `Outer`, and `Other.Inner` is
//! another class. On main a module variable holding one was a JavaScript object.

use super::class_methods_across_modules::verified_modules;
use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: variables of the module and of a function,
/// lists, dictionaries and tuples of two classes named `Inner`.
#[test]
fn nested_classes_by_their_path() -> TestResult {
    verified_program("nested_classes_by_their_path").map(drop)
}

/// Behaviour, against `CPython`: a class in a class in a class, an enum and a
/// generic class, where nothing but the value says the type.
#[test]
fn nested_classes_two_deep() -> TestResult {
    verified_program("nested_classes_two_deep").map(drop)
}

/// Behaviour, against `CPython`: `Outer.Box[int]` as an annotation and as a
/// call, and nested classes in `isinstance`, `match` and as bases.
#[test]
fn nested_generic_classes() -> TestResult {
    verified_program("nested_generic_classes").map(drop)
}

/// Behaviour, against `CPython`: nested enums, named tuples and dataclasses in
/// every use of one that is not nested, with `__name__` and `__qualname__` of a
/// class known before the program runs and of one that is not.
#[test]
fn nested_classes_of_every_kind() -> TestResult {
    verified_program("nested_classes_of_every_kind").map(drop)
}

/// Behaviour, against `CPython`: nested exceptions raised, caught and printed,
/// one below a sibling and one below a class nested in another.
#[test]
fn nested_exceptions() -> TestResult {
    verified_program("nested_exceptions").map(drop)
}

/// Behaviour, against `CPython`: classes nested in one that another module
/// declares, imported under another name or reached through the module.
#[test]
fn nested_classes_of_another_module() -> TestResult {
    verified_modules("nested_classes_of_another_module")
}
