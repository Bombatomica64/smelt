//! The cross-language matrix: TypeScript importing Python and Python
//! importing TypeScript, checked end to end against Node and `CPython`.
//!
//! Each case under `fixtures/cross-language/<case>/` has three parts:
//!
//! * `smelt/`: a mixed program, `main.ts` or `main.py` plus the module it
//!   imports from the OTHER language;
//! * `oracle/`: the same program written in the entry's language alone (the
//!   imported module translated by hand), which Node or `python3` runs;
//! * `expected.stdout`: what that oracle prints.
//!
//! A case passes when (1) the oracle still prints `expected.stdout`, which
//! keeps the golden honest, and (2) `smelt build`, with the type gate at its
//! default (no `--allow-type-errors`), produces a crate whose run prints the
//! same. The rows cover each kind of thing a module exports (functions,
//! classes, constants, re-exports, generics), a throw crossing the seam and
//! async code crossing it, in both directions.

mod common;

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use common::{
    PYTHON_ORACLE, TempProject, TestResult, ensure_eq, ensure_program_prints,
    hold_print_flusher_back, node_runs_typescript, node_typescript_stdout, output_within,
    program_run_limit, python_runs_corpus, smelt, utf8_path, workspace_root,
};
use smelt_specialize::prereq::missing_prerequisite;

/// Files as `(path relative to their root, contents)`.
type Files = Vec<(String, String)>;

/// Every file under `dir`, as `(path relative to dir, contents)`, sorted.
/// A package (`pkg/__init__.py`) or barrel directory keeps its layout.
fn read_files(dir: &Path) -> TestResult<Files> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for listed in fs::read_dir(&current)? {
            let entry = listed?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                // A bytecode cache a local oracle run left is not a source.
                if entry.file_name() != "__pycache__" {
                    pending.push(path);
                }
            } else {
                let relative = path.strip_prefix(dir)?.to_string_lossy().into_owned();
                files.push((relative, fs::read_to_string(&path)?));
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Writes `files` (relative paths) under `root`, creating directories.
fn write_files(root: &Path, files: &[(String, String)]) -> TestResult {
    for (name, text) in files {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, text)?;
    }
    Ok(())
}

/// What `python3` prints running `main.py` among `files`.
///
/// `-E -s` keeps the environment and user site out; `-I` would also drop the
/// script's directory from `sys.path`, which the oracle's sibling module
/// needs. `-B` writes no `__pycache__` into the temp copy.
fn python_stdout(files: &[(String, String)]) -> TestResult<String> {
    let project = TempProject::new()?;
    let root = project.path().join("python-oracle");
    write_files(&root, files)?;
    let mut command = Command::new("python3");
    command
        .current_dir(&root)
        .env_clear()
        .args(["-E", "-s", "-B", "main.py"]);
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    let output = output_within(&mut command, program_run_limit(), "python3 on the oracle")?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "python3 failed on the oracle\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// Checks the oracle of `case` still prints `expected`; skips (with a note)
/// when the oracle's runtime is absent.
fn ensure_oracle_agrees(case: &str, oracle: &Path, entry: &str, expected: &str) -> TestResult {
    let files = read_files(oracle)?;
    let stdout = if entry == "main.ts" {
        if !node_runs_typescript() {
            return missing_prerequisite::<Box<dyn std::error::Error>>(case, common::NODE_ORACLE);
        }
        let borrowed = files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect::<Vec<_>>();
        node_typescript_stdout(&borrowed, entry)?
    } else {
        if !python_runs_corpus() {
            return missing_prerequisite::<Box<dyn std::error::Error>>(case, PYTHON_ORACLE);
        }
        python_stdout(&files)?
    };
    ensure_eq(
        &stdout,
        &expected.to_owned(),
        format!("{case}: the oracle's stdout is not the golden"),
    )
}

/// Runs matrix case `case`: the oracle check, then the Smelt build and run.
fn verify_case(case: &str) -> TestResult {
    verify_edited_case(case, |_| Ok(()))
}

/// [`verify_case`] with `edit` made to the generated crate (its directory)
/// before it is compiled.
fn verify_edited_case(case: &str, edit: impl FnOnce(&Path) -> TestResult) -> TestResult {
    let fixture = workspace_root()?
        .join("crates/smelt-transpiler/tests/fixtures/cross-language")
        .join(case);
    let expected = fs::read_to_string(fixture.join("expected.stdout"))?;
    let sources = read_files(&fixture.join("smelt"))?;
    let entry = if sources.iter().any(|(name, _)| name == "main.ts") {
        "main.ts"
    } else {
        "main.py"
    };
    ensure_oracle_agrees(case, &fixture.join("oracle"), entry, &expected)?;

    let project = TempProject::new()?;
    let root = project.path();
    write_files(&root.join("src"), &sources)?;
    fs::write(
        root.join("Smelt.toml"),
        format!(
            r#"[project]
name = "cross-language-matrix"
version = "0.1.0"

[sources]
entries = ["src/{entry}"]

[output]
target = "./dist"
crate-name = "xlang_{case}"
build = false
"#
        ),
    )?;
    let manifest = utf8_path(&root.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest, "build"])?;
    edit(&root.join("dist"))?;
    ensure_program_prints(root, &expected, format!("{case}: generated Rust stdout"))
}

/// TypeScript calls Python functions: `int`/`float`/`str`/`list` parameters,
/// and a defaulted parameter the caller omits or passes.
#[test]
fn ts_imports_py_functions() -> TestResult {
    verify_case("ts_imports_py_functions")
}

/// Python's `print` and TypeScript's `console.log` in one program, each in a
/// burst: the lines come out in program order. The thread that would also write
/// Python's lines is held back, so the order is the program's own doing.
#[test]
fn ts_imports_py_printing() -> TestResult {
    verify_edited_case("ts_imports_py_printing", hold_print_flusher_back)
}

/// TypeScript constructs a Python class, calls its methods and reads and
/// writes its fields, `camelCase` names included.
#[test]
fn ts_imports_py_classes() -> TestResult {
    verify_case("ts_imports_py_classes")
}

/// TypeScript imports a Python class that has the name of a type of the program.
#[test]
fn ts_imports_py_class_of_its_own_name() -> TestResult {
    verify_case("ts_imports_py_class_of_its_own_name")
}

/// TypeScript reads Python module constants.
#[test]
fn ts_imports_py_constants() -> TestResult {
    verify_case("ts_imports_py_constants")
}

/// TypeScript imports names a Python package re-exports from its submodules.
#[test]
fn ts_imports_py_reexports() -> TestResult {
    verify_case("ts_imports_py_reexports")
}

/// TypeScript calls a generic Python function, which keeps its type parameter.
#[test]
fn ts_imports_py_generics() -> TestResult {
    verify_case("ts_imports_py_generics")
}

/// A Python `raise` is caught by a TypeScript `try`.
#[test]
fn ts_imports_py_errors() -> TestResult {
    verify_case("ts_imports_py_errors")
}

/// TypeScript awaits a Python coroutine.
#[test]
fn ts_imports_py_async() -> TestResult {
    verify_case("ts_imports_py_async")
}

/// Python calls TypeScript functions, `camelCase` names included.
#[test]
fn py_imports_ts_functions() -> TestResult {
    verify_case("py_imports_ts_functions")
}

/// Python constructs a TypeScript class, calls its methods and reads its
/// fields, `camelCase` names included.
#[test]
fn py_imports_ts_classes() -> TestResult {
    verify_case("py_imports_ts_classes")
}

/// Python imports a TypeScript class and declares another of its name.
#[test]
fn py_imports_ts_class_of_its_own_name() -> TestResult {
    verify_case("py_imports_ts_class_of_its_own_name")
}

/// Python reads TypeScript `export const`s: numbers, strings and an array.
#[test]
fn py_imports_ts_constants() -> TestResult {
    verify_case("py_imports_ts_constants")
}

/// Python asks TypeScript tables for a key, and walks one: tables that are only asked are a
/// `match` on the TypeScript side.
#[test]
fn py_imports_ts_tables() -> TestResult {
    verify_case("py_imports_ts_tables")
}

/// Python imports names a TypeScript barrel re-exports.
#[test]
fn py_imports_ts_reexports() -> TestResult {
    verify_case("py_imports_ts_reexports")
}

/// Python calls a generic TypeScript function, which keeps its type parameter.
#[test]
fn py_imports_ts_generics() -> TestResult {
    verify_case("py_imports_ts_generics")
}

/// A Python list passed to a generic function that also appends to it, one of
/// each language: the result comes back at the caller's type, not as the untyped
/// value a body shared by every type returns.
#[test]
fn py_imports_ts_mutating_generics() -> TestResult {
    verify_case("py_imports_ts_mutating_generics")
}

/// A TypeScript `throw` is caught by a Python `try`.
#[test]
fn py_imports_ts_errors() -> TestResult {
    verify_case("py_imports_ts_errors")
}

/// Python gives a TypeScript error class without a constructor the options of `Error`,
/// which no TypeScript of the program does.
#[test]
fn py_gives_ts_error_options() -> TestResult {
    verify_case("py_gives_ts_error_options")
}

/// A tuple TypeScript writes under two names beside a Python module that keys
/// sets and dictionaries by tuples, which stay values.
#[test]
fn ts_imports_py_tuples() -> TestResult {
    verify_case("ts_imports_py_tuples")
}

/// A tuple TypeScript changes reaches Python as a tuple, which equals by value.
#[test]
fn py_imports_ts_tuples() -> TestResult {
    verify_case("py_imports_ts_tuples")
}

/// Python awaits a TypeScript async function.
#[test]
fn py_imports_ts_async() -> TestResult {
    verify_case("py_imports_ts_async")
}

/// `asyncio.gather`, `create_task` and `wait_for` take the promise of a
/// TypeScript function: it ends in the order of its timer, a timeout stops the
/// wait, and what it throws has the `__context__` of the code that awaits it.
#[test]
fn py_imports_ts_tasks() -> TestResult {
    verify_case("py_imports_ts_tasks")
}

/// TypeScript awaits Python coroutines that wait, time out and gather, alone
/// and in a `Promise.all`.
#[test]
fn ts_imports_py_tasks() -> TestResult {
    verify_case("ts_imports_py_tasks")
}

/// Writes a project whose entry is `src/<entry>` among `sources`, with its crate
/// named `crate_name`, and returns the manifest path argument.
fn write_project(
    root: &Path,
    entry: &str,
    sources: &[(String, String)],
    crate_name: &str,
) -> TestResult<String> {
    write_files(&root.join("src"), sources)?;
    fs::write(
        root.join("Smelt.toml"),
        format!(
            "[project]\nname = \"cross-language-matrix\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/{entry}\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"{crate_name}\"\nbuild = false\n"
        ),
    )?;
    Ok(utf8_path(&root.join("Smelt.toml"))?)
}

/// A build writes the cross-language stubs (`mathlib.d.ts`, `arith.pyi`)
/// beside the sources; a second build over the same tree resolves each
/// import to the SOURCE again, never to the stub, and prints the same.
#[test]
fn a_second_build_resolves_sources_not_their_stubs() -> TestResult {
    for (case, entry) in [
        ("ts_imports_py_functions", "main.ts"),
        ("py_imports_ts_functions", "main.py"),
    ] {
        let fixture = workspace_root()?
            .join("crates/smelt-transpiler/tests/fixtures/cross-language")
            .join(case);
        let expected = fs::read_to_string(fixture.join("expected.stdout"))?;
        let project = TempProject::new()?;
        let root = project.path();
        let sources = read_files(&fixture.join("smelt"))?;
        let manifest = write_project(root, entry, &sources, &format!("xlang_rebuild_{case}"))?;
        smelt(&["--manifest-path", &manifest, "build"])?;
        smelt(&["--manifest-path", &manifest, "build"])?;
        ensure_program_prints(
            root,
            &expected,
            format!("{case}: stdout after a second build"),
        )?;
    }
    Ok(())
}

/// A project module named like a standard-library module `CPython` never lets
/// a script shadow (`math`) does not replace it: `import math` is the
/// standard library, as under `python3` and ty.
#[test]
fn a_project_module_never_shadows_a_builtin_stdlib_module() -> TestResult {
    let sources = vec![
        (
            "math.py".to_owned(),
            "def sqrt(x: float) -> float:\n    return -1.0\n".to_owned(),
        ),
        (
            "main.py".to_owned(),
            "import math\n\nprint(math.sqrt(16.0))\n".to_owned(),
        ),
    ];
    if python_runs_corpus() {
        ensure_eq(
            &python_stdout(&sources)?,
            &"4.0\n".to_owned(),
            "python3 imports the builtin math",
        )?;
    }
    let project = TempProject::new()?;
    let root = project.path();
    let manifest = write_project(root, "main.py", &sources, "xlang_unshadowable_math")?;
    smelt(&["--manifest-path", &manifest, "build"])?;
    ensure_program_prints(root, "4.0\n", "generated Rust imports the builtin math")
}
