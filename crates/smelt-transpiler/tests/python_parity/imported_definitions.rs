//! Functions, methods, type aliases, protocols, exceptions and decorators used
//! in another module than the one that writes them.

use std::fs;

use super::class_methods_across_modules::{MANIFEST, verified_modules};
use crate::common::{TempProject, TestResult, ensure, smelt_in};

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
///
/// Planted defect (2026-12-26, restored after): the names of the calling module
/// read in the other's function fails this test.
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
///
/// Planted defects (2026-12-26, restored after): an exception class not
/// taken from the other module, and a `TYPE_CHECKING` block that runs, each fail
/// this test.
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

/// A function that only runs for the types it is called with, which no module
/// calls, is reported where it is written; one that another module calls is
/// not.
#[test]
fn a_function_no_module_calls_is_reported() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("Smelt.toml"), MANIFEST)?;
    fs::write(
        root.join("src/lib.py"),
        "class Item:\n    def __init__(self, n: int) -> None:\n        self.n = n\n\n\ndef made(of: type[Item]) -> int:\n    return of(3).n\n",
    )?;
    fs::write(root.join("src/main.py"), "import lib\n\nprint(1)\n")?;
    let reported = smelt_in(root, &["build"])
        .err()
        .map_or_else(String::new, |error| error.to_string());
    ensure(
        reported.contains("lib.py:7:12"),
        format!("`made` is not reported where it is written: {reported}"),
    )?;
    fs::write(
        root.join("src/main.py"),
        "from lib import Item, made\n\nprint(made(Item))\n",
    )?;
    smelt_in(root, &["build"]).map(|_| ())
}

/// Behaviour, against `CPython`: a class given to a function as `lib.Item`,
/// under any name of the module, as by its own name.
#[test]
fn classes_named_by_their_module() -> TestResult {
    verified_modules("classes_named_by_their_module")
}

/// Behaviour, against `CPython`: `isinstance(x, m.Order)`, alone and in a
/// tuple, under any name of the module.
#[test]
fn classes_tested_by_their_module() -> TestResult {
    verified_modules("classes_tested_by_their_module")
}

/// Behaviour, against `CPython`: a class that a package exports under another
/// name is the class itself in the annotation of a function and of a module
/// variable, so a `list[Purchase]` extends a `list[Order]`.
#[test]
fn classes_exported_under_another_name() -> TestResult {
    verified_modules("classes_exported_under_another_name")
}

/// Behaviour, against `CPython`: a function reads and stores the attributes of a
/// class of a module that is lowered later, which it imports under
/// `TYPE_CHECKING`, inside the function, or as a module that imports this one.
///
/// Planted defect (2026-12-27, restored after): bodies that do not wait
/// (`queue_waiting_bodies` returning at once) do not know the attributes.
#[test]
fn functions_use_classes_of_modules_in_a_cycle() -> TestResult {
    for name in [
        "annotations_of_modules_in_a_cycle",
        "imports_inside_functions_of_a_cycle",
        "modules_that_import_each_other",
    ] {
        verified_modules(name)?;
    }
    Ok(())
}
