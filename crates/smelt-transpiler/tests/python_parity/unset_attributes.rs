//! An attribute a class declares without a value (`side: float`).

use std::fs;

use crate::common::{TempProject, TestResult, ensure, ensure_build_prints, some_record_stores};
use crate::verified_program;

/// Reading an attribute nothing stored raises `AttributeError`, wherever the
/// read is; one that every constructor stores keeps a plain field.
#[test]
fn an_attribute_without_a_value_is_missing_until_stored() -> TestResult {
    let sources = verified_program("unset_attributes")?;
    ensure(
        some_record_stores(&sources, "side: Option<f64>,"),
        "an attribute that may be missing is not kept as an optional",
    )?;
    ensure(
        sources.contains("name: String"),
        "an attribute that is always stored is not kept plainly",
    )
}

/// A subclass in another module leaves out what its base always stores: the
/// base, lowered first, already allows for it. What `python3` prints.
#[test]
fn a_subclass_in_another_module_leaves_the_attribute_out() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root)?;
    fs::write(
        root.join("base.py"),
        "class Shape:\n    side: int\n\n    def __init__(self) -> None:\n        self.side = 3\n\n    def text(self) -> str:\n        return f\"side {self.side}\"\n",
    )?;
    fs::write(
        root.join("app.py"),
        "from base import Shape\n\n\nclass Bare(Shape):\n    def __init__(self) -> None:\n        self.kind = \"bare\"\n\n\nprint(Shape().text())\nbare = Bare()\ntry:\n    print(bare.text())\nexcept AttributeError as error:\n    print(bare.kind, error)\nbare.side = 1\nprint(bare.text())\n",
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"unsetattr\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"app.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"unsetattr\"\nbuild = false\n",
    )?;
    ensure_build_prints(
        root,
        "side 3\nbare 'Bare' object has no attribute 'side'\nside 1\n",
        "the instances of the two classes",
    )
}
