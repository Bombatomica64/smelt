//! Functions, methods, type aliases, protocols, exceptions and decorators used
//! in another module than the one that writes them.

use super::class_methods_across_modules::verified_modules;
use crate::common::TestResult;

/// Behaviour, against `CPython`: functions of another module that are lowered
/// for the types they are called with (abstract collections, bounds,
/// constraints, `type[T]`, a value or a function), called by name, by another
/// name and through the module.
#[test]
fn imported_functions() -> TestResult {
    verified_modules("imported_functions")
}

/// Behaviour, against `CPython`: such a function reads the names of its own
/// module where both modules have them.
#[test]
fn names_of_two_modules() -> TestResult {
    verified_modules("names_of_two_modules")
}

/// Behaviour, against `CPython`: a function that a package imports from its
/// modules and gives on, one that a third module calls, and relative imports.
#[test]
fn reexported_functions() -> TestResult {
    verified_modules("reexported_functions")
}

/// Behaviour, against `CPython`: type aliases, protocols of functions,
/// exceptions and named tuples of another module, and the types that
/// `if TYPE_CHECKING:` imports from a module that imports this one.
#[test]
fn imported_types() -> TestResult {
    verified_modules("imported_types")
}

/// Behaviour, against `CPython`: methods of classes of another module with
/// bounds, abstract collections and overloads, and its decorators, which run
/// when the program does.
#[test]
fn imported_classes_and_decorators() -> TestResult {
    verified_modules("imported_classes_and_decorators")
}
