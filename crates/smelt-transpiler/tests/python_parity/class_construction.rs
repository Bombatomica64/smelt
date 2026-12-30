//! What a class's construction runs: the `__init__` of exceptions and dataclasses,
//! and a dataclass's `__post_init__`.

use std::fs;

use crate::common::{TempProject, TestResult, ensure, ensure_build_prints};
use crate::verified_program;

/// A base's `__init__` calls what the instance's own class overrides.
#[test]
fn a_base_init_calls_the_overridden_methods_of_every_kind_of_class() -> TestResult {
    verified_program("init_of_every_class").map(drop)
}

/// The generated constructor ends in `__post_init__`, given the `InitVar`s; a
/// field it does not take is kept as an optional only when nothing stores it.
#[test]
fn a_dataclass_constructor_runs_post_init() -> TestResult {
    let sources = verified_program("dataclass_construction")?;
    ensure(
        sources.contains("\n    size: Option<SmeltPyInt>,\n"),
        "a field nothing computes is not kept as an optional",
    )?;
    ensure(
        sources.contains("\n    area: SmeltPyInt,\n"),
        "a field `__post_init__` computes is not kept plainly",
    )
}

/// The defaults of a dataclass in another module run in that module. What
/// `python3` prints.
#[test]
fn a_dataclass_inherits_the_defaults_of_another_module() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root)?;
    fs::write(
        root.join("base.py"),
        "from dataclasses import dataclass, field\n\n\ndef first() -> list[int]:\n    return [1]\n\n\ndef limit() -> int:\n    print(\"limit\")\n    return 9\n\n\n@dataclass\nclass Base:\n    items: list[int] = field(default_factory=first)\n    top: int = limit()\n\n    def __post_init__(self) -> None:\n        self.items.append(self.top)\n",
    )?;
    fs::write(
        root.join("app.py"),
        "from dataclasses import dataclass\n\nfrom base import Base\n\n\n@dataclass\nclass Sub(Base):\n    name: str = \"n\"\n\n\nprint(Sub(), Sub([], 2, \"m\"))\nSub().items.append(3)\nprint(Sub().items)\n",
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"dcmodules\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"app.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"dcmodules\"\nbuild = false\n",
    )?;
    ensure_build_prints(
        root,
        "limit\nSub(items=[1, 9], top=9, name='n') Sub(items=[2], top=2, name='m')\n[1, 9]\n",
        "the instances of the dataclass below",
    )
}

/// `@dataclass` keeps an `__init__` the class writes: its fields are still
/// those of `__repr__` and of the dataclasses below.
#[test]
fn a_dataclass_keeps_its_own_init() -> TestResult {
    verified_program("dataclass_own_init").map(drop)
}

/// Such an `__init__` may leave a field unset, which reads as an
/// `AttributeError`; `==` and `repr` are over the fields, and no `__post_init__`
/// runs.
#[test]
fn the_fields_of_a_dataclass_with_its_own_init() -> TestResult {
    verified_program("dataclass_own_init_fields").map(drop)
}

/// A dataclass below one that writes its `__init__` gets a constructor of its
/// own, which runs the `default_factory`s and `__post_init__`.
#[test]
fn a_dataclass_below_one_with_its_own_init_gets_a_constructor() -> TestResult {
    verified_program("dataclass_below_own_init").map(drop)
}

/// Two instances of one class are equal when their fields are, whatever type
/// they are held at; those of a base and a subclass never are.
#[test]
fn dataclasses_compare_the_fields_of_one_class() -> TestResult {
    verified_program("dataclass_equality_by_class").map(drop)
}

/// A plain class below a dataclass, and a dataclass over a plain class.
#[test]
fn dataclasses_and_plain_classes_inherit_from_each_other() -> TestResult {
    verified_program("dataclass_and_plain_classes").map(drop)
}

/// `self.size = 3` with `size` a property of a base calls its setter, and
/// declares no field.
#[test]
fn a_stored_property_is_no_field() -> TestResult {
    let sources = verified_program("super_property_store")?;
    ensure(
        !sources.contains("size: SmeltPyInt"),
        "a property has a field",
    )
}

/// Behaviour, against `CPython`: a descriptor's fields hold what its constructor
/// computed when the class was made, which only running it tells.
#[test]
fn descriptor_state() -> TestResult {
    verified_program("descriptor_state").map(drop)
}

/// Behaviour, against `CPython`: `__get__` and `__set__` take the instance as
/// `object`, `Any`, an optional and a base class.
#[test]
fn descriptor_instances() -> TestResult {
    verified_program("descriptor_instances").map(drop)
}
