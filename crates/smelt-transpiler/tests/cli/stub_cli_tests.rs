//! The declarations written beside a Python module: its `.pyi` and `.d.ts`.

use crate::common;

use std::{fs, path::Path, process::Command};

use common::{TempProject, TestResult, ensure};

/// Runs `smelt build` over a project with the sources `files`, the first of
/// them its entry, and answers whether it built, and what it reported.
fn build(dir: &Path, files: &[(&str, &str)]) -> TestResult<(bool, String)> {
    fs::create_dir_all(dir.join("src"))?;
    for (name, text) in files {
        fs::write(dir.join("src").join(name), text)?;
    }
    let entry = files.first().map_or("", |(name, _)| name);
    fs::write(
        dir.join("Smelt.toml"),
        format!(
            "[project]\nname = \"stubs\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/{entry}\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"stubs\"\nbuild = false\n"
        ),
    )?;
    let output = Command::new(env!("CARGO_BIN_EXE_smelt"))
        .current_dir(dir)
        .arg("build")
        .output()?;
    let report = String::from_utf8_lossy(&output.stderr).into_owned();
    Ok((output.status.success(), report))
}

/// One module with every kind of generic definition: legacy and PEP 695
/// parameters, bounds, constraints, `ParamSpec`, `TypeVarTuple`, aliases,
/// protocols, overloads, properties, inherited and defaulted constructors.
///
/// The `.pyi` keeps what the author wrote and fills in what they left out. The
/// `.d.ts` declares what the program has of it: no copy made for one call, and
/// no name the lowering made up.
#[test]
fn declarations_keep_every_kind_of_generic() -> TestResult {
    let stubs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stubs");
    let module = fs::read_to_string(stubs.join("generic_families.py"))?;
    let main = fs::read_to_string(stubs.join("main.py"))?;
    let temp = TempProject::new()?;
    let files = [
        ("main.py", main.as_str()),
        ("generic_families.py", module.as_str()),
    ];
    let (built, report) = build(temp.path(), &files)?;
    ensure(built, report)?;
    for extension in ["pyi", "d.ts"] {
        let name = format!("generic_families.{extension}");
        let written = fs::read_to_string(temp.path().join("src").join(&name))?;
        let expected = fs::read_to_string(stubs.join(&name))?;
        ensure(
            written == expected,
            format!("`{name}` is not the expected one:\n{written}"),
        )?;
    }
    Ok(())
}

/// A Python module whose generics TypeScript uses.
const STACK: &str = r#"
class Dog:
    def __init__(self, name: str) -> None:
        self.name = name


class Stack[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> None:
        self.items.append(item)

    @property
    def size(self) -> int:
        return len(self.items)


def loudest[D: Dog](dogs: list[D]) -> D:
    return dogs[0]


def letters(word: str) -> set[str]:
    return set(word)
"#;

/// What TypeScript is told of a Python module's generics is what they are: the
/// argument of a class, the bound of a function, a property and a set.
#[cfg(feature = "ty")]
#[test]
fn typescript_is_checked_against_the_generics_of_python() -> TestResult {
    let correct = [
        "const stack = new Stack<number>();",
        "stack.push(1);",
        "const size: number = stack.size;",
        "const dog: Dog = loudest([new Dog(\"rex\")]);",
        "const unique: number = letters(\"abca\").size;",
        "console.log(size, dog.name, unique);",
    ];
    let source = |lines: &[&str]| {
        format!(
            "import {{ Dog, Stack, letters, loudest }} from \"./stack\";\n{}\n",
            lines.join("\n")
        )
    };
    let temp = TempProject::new()?;
    let files = [
        ("main.ts", source(&correct)),
        ("stack.py", STACK.to_owned()),
    ];
    let (built, report) = build(
        temp.path(),
        &files.each_ref().map(|(name, text)| (*name, text.as_str())),
    )?;
    ensure(built, report)?;
    for (position, wrong, code) in [
        (1, "stack.push(\"one\");", "TS2345"),
        (2, "const size: string = stack.size;", "TS2322"),
        (3, "const dog: Dog = loudest([1]);", "TS2322"),
        (
            4,
            "const unique: number = letters(\"abca\").length;",
            "TS2339",
        ),
    ] {
        let mut lines = correct;
        if let Some(line) = lines.get_mut(position) {
            *line = wrong;
        }
        let main = source(&lines);
        let project = TempProject::new()?;
        let (accepted, errors) = build(project.path(), &[("main.ts", &main), ("stack.py", STACK)])?;
        ensure(
            !accepted && errors.contains(code),
            format!("`{wrong}` is not {code}: {errors}"),
        )?;
    }
    Ok(())
}
