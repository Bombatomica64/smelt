//! The text of an instance whose class writes none: `<__main__.C object at 0x..>`.

use std::fs;

use crate::common::{TempProject, TestResult, cargo_run_manifest, ensure, ensure_eq, smelt_in};
use crate::verified_program;

/// The text names the class of the instance and its address: the same one each
/// time for an instance, another for another live one. The fixture replaces the
/// addresses themselves.
#[test]
fn an_instance_without_a_text_shows_its_class_and_address() -> TestResult {
    let sources = verified_program("default_object_text")?;
    ensure(
        sources.contains("object at {:#x}>"),
        "no class writes the text `object` gives",
    )
}

/// The name in the text is the class's own after its module's, whatever type
/// the instance is held at. What `python3` prints.
#[test]
fn the_text_of_an_instance_names_the_module_of_its_class() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    let shop = root.join("src/shop");
    fs::create_dir_all(shop.join("sub"))?;
    fs::write(shop.join("__init__.py"), "")?;
    fs::write(shop.join("sub/__init__.py"), "")?;
    fs::write(
        shop.join("base.py"),
        "class Wheel:\n    class Rim:\n        pass\n\n\nclass Part:\n    pass\n\n\ndef where() -> str:\n    return __name__\n",
    )?;
    fs::write(
        shop.join("sub/deep.py"),
        "from shop.base import Part\n\n\nclass Bolt(Part):\n    pass\n\n\ndef where() -> str:\n    return __name__\n",
    )?;
    fs::write(
        root.join("src/main.py"),
        "from typing import Any\n\nfrom shop.base import Part, Wheel, where\nfrom shop.sub.deep import Bolt\nfrom shop.sub.deep import where as deep\n\n\nclass Only:\n    pass\n\n\ndef name(text: str) -> str:\n    \"\"\"The text without its addresses.\"\"\"\n    parts = text.split(\"0x\")\n    shown = parts[0]\n    for part in parts[1:]:\n        shown += \"ADDR\" + part[part.index(\">\") :]\n    return shown\n\n\nprint(__name__, where(), deep())\nprint(name(str(Wheel())), name(repr([Wheel.Rim()])))\nparts: list[Part] = [Bolt(), Part()]\nprint(name(str(parts)))\nloose: Any = Only()\nprint(name(str(loose)), str(loose) == repr(loose))\n",
    )?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"objecttext\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"objecttext\"\nbuild = false\n",
    )?;
    smelt_in(root, &["build"])?;
    let stdout = cargo_run_manifest(&root.join("dist/Cargo.toml"))?;
    ensure_eq(
        &stdout,
        &"__main__ shop.base shop.sub.deep\n<shop.base.Wheel object at ADDR> [<shop.base.Wheel.Rim object at ADDR>]\n[<shop.sub.deep.Bolt object at ADDR>, <shop.base.Part object at ADDR>]\n<__main__.Only object at ADDR> True\n"
            .to_owned(),
        "the names of the classes",
    )
}
