//! Date options that stand in a constant, in the module that uses them or in another.

use crate::common;

use std::fs;

use common::{BUILD, TempProject, TestResult, ensure, smelt_in};

/// The runtime's choice of a pattern for options that the program finds out.
const CHOICE: &str = "SmeltDateOptions";

/// Whether the program of `main`, beside a module `options`, chooses a pattern as it runs.
fn chooses(options: &str, main: &str) -> TestResult<bool> {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/options.ts"), options)?;
    fs::write(root.join("src/main.ts"), main)?;
    fs::write(
        root.join("Smelt.toml"),
        "[project]\nname = \"dates\"\nversion = \"0.1.0\"\n\n[sources]\nroots = [\"src\"]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"dist\"\nbuild = false\n",
    )?;
    smelt_in(root, BUILD)?;
    let mut found = false;
    for entry in fs::read_dir(root.join("dist/src"))? {
        found |= fs::read_to_string(entry?.path())?.contains(CHOICE);
    }
    Ok(found)
}

/// Options written once are as good as those written in the call, and the compiler
/// settles their pattern, as long as no module can change the object.
#[test]
fn constant_date_options_are_settled_unless_something_changes_them() -> TestResult {
    let options =
        "export const DAY: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long' };\n";
    let read = "import { DAY } from './options';\nconst FULL = { ...DAY, year: 'numeric' } as const;\nconsole.log(new Date(0).toLocaleDateString('it-IT', DAY), new Date(0).toLocaleDateString('it-IT', { ...DAY, weekday: 'long' }), FULL.year);\n";
    ensure(!chooses(options, read)?, "a constant is not settled")?;

    let changed = "import { DAY } from './options';\nDAY.month = 'short';\nconsole.log(new Date(0).toLocaleDateString('it-IT', DAY));\n";
    ensure(
        chooses(options, changed)?,
        "a write in an importer is not seen",
    )?;

    let handed_on = "import { DAY } from './options';\nfunction change(o: Intl.DateTimeFormatOptions): void { o.month = 'short'; }\nchange(DAY);\nconsole.log(new Date(0).toLocaleDateString('it-IT', DAY));\n";
    ensure(
        chooses(options, handed_on)?,
        "a callee that gets the object is not seen",
    )
}
