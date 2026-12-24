//! The value a class body gives an attribute (`side: float = 3.0`).

use std::fs;

use crate::common::{TempProject, TestResult, cargo_run_manifest, ensure, ensure_eq, smelt_in};
use crate::{verified_program, verify_python_parity};

/// An instance has the attributes its class and the classes above give a value,
/// the nearest first, until it has its own; the value is evaluated once and
/// shared, and a constructor that reads one sees the subclass's.
#[test]
fn instances_start_from_the_class_values() -> TestResult {
    let sources = verified_program("class_attribute_defaults")?;
    ensure(
        sources.contains("Shape::new(scale, Some("),
        "a base constructor that reads the attribute is not given the subclass's value",
    )
}

/// The same of a dataclass over a plain class, and a plain class over it.
#[test]
fn dataclasses_beside_class_values() -> TestResult {
    verify_python_parity("class_attribute_defaults_dataclass")
}

/// A subclass in another module gives the value a base constructor reads: the
/// base, lowered first, already takes it. What `python3` prints.
#[test]
fn a_subclass_in_another_module_gives_its_value() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root)?;
    fs::write(
        root.join("base.py"),
        "class Shape:\n    side: int = 3\n    kind = \"shape\"\n\n    def __init__(self) -> None:\n        self.area: int = self.side * self.side\n\n    def text(self) -> str:\n        return f\"{self.kind} {self.side} {self.area}\"\n",
    )?;
    fs::write(
        root.join("app.py"),
        "from base import Shape\n\n\nclass Big(Shape):\n    side: int = 4\n    kind = \"big\"\n\n\nprint(Shape().text(), Big().text(), Shape.side, Big.kind)\n",
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"classvalues\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"app.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"classvalues\"\nbuild = false\n",
    )?;
    smelt_in(root, &["build"])?;
    let stdout = cargo_run_manifest(&root.join("dist/Cargo.toml"))?;
    ensure_eq(
        &stdout,
        &"shape 3 9 big 4 16 3 big\n".to_owned(),
        "the instances of the two classes",
    )
}
