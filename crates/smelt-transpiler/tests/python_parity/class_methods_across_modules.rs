//! Class methods inherited by a class of another module.
//!
//! Each `fixtures/python-modules/<name>/` is a program of several modules:
//! `main.py` is its entry and `stdout` what it prints.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::common::{
    PYTHON_ORACLE, TempProject, TestResult, cargo_run_manifest, ensure, ensure_eq, output_within,
    program_run_limit, python_runs_corpus, smelt_in, workspace_root,
};
use smelt_specialize::prereq::missing_prerequisite;

/// The manifest of a program whose entry is `src/main.py`.
pub(super) const MANIFEST: &str = r#"[project]
name = "python-modules"
version = "0.1.0"

[sources]
entries = ["src/main.py"]

[output]
target = "./dist"
crate-name = "python_modules"
build = false
"#;

/// Behaviour, against `CPython`: a function copied for a type at a call from
/// another module reads and writes the variables of its own module, where the
/// caller has variables of the same names and other types.
#[test]
fn a_copied_function_uses_the_variables_of_its_module() -> TestResult {
    verified_modules("variables_of_the_module_called")
}

/// Behaviour, against `CPython`: the names in an inherited class method are
/// those of the module that wrote it (its functions, constants, imported
/// aliases, exceptions, module state and default objects), whatever the module
/// of the class it is called on calls the same.
#[test]
fn a_class_method_reads_the_names_of_the_module_that_wrote_it() -> TestResult {
    for name in [
        "names_of_the_writing_module",
        "one_default_object",
        "state_of_the_writing_module",
    ] {
        verified_modules(name)?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: `cls` is the class called on, for what the
/// method constructs, returns as `Self`, calls and stores.
#[test]
fn cls_is_a_class_of_another_module() -> TestResult {
    for name in [
        "class_attributes_of_each_class",
        "instances_of_the_class_called_on",
        "overridden_in_a_third_class",
        "self_of_the_class_called_on",
    ] {
        verified_modules(name)?;
    }
    Ok(())
}

/// Build the program `name`, and check that it prints its `stdout`, as
/// `python3` does.
pub(super) fn verified_modules(name: &str) -> TestResult {
    verified_modules_sources(name).map(|_| ())
}

/// [`verified_modules`], answering the generated sources, one after another.
pub(super) fn verified_modules_sources(name: &str) -> TestResult<String> {
    let fixture = workspace_root()?
        .join("crates/smelt-transpiler/tests/fixtures/python-modules")
        .join(name);
    let expected = fs::read_to_string(fixture.join("stdout"))?;
    ensure_python_prints(name, &fixture, &expected)?;
    let project = TempProject::new()?;
    let root = project.path();
    copy_modules(&fixture, &root.join("src"))?;
    fs::write(root.join("Smelt.toml"), MANIFEST)?;
    smelt_in(root, &["build"])?;
    let stdout = cargo_run_manifest(&root.join("dist/Cargo.toml"))?;
    ensure_eq(
        &stdout.as_str(),
        &expected.as_str(),
        format!("{name}: generated Rust stdout"),
    )?;
    let mut sources = String::new();
    for entry in fs::read_dir(root.join("dist/src"))? {
        sources.push_str(&fs::read_to_string(entry?.path())?);
    }
    Ok(sources)
}

/// Copy the Python files of `from`, and of the packages in it, to `to`.
fn copy_modules(from: &Path, to: &Path) -> TestResult {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let path = entry?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if path.is_dir() {
            copy_modules(&path, &to.join(name))?;
        } else if path.extension().is_some_and(|kind| kind == "py") {
            fs::copy(&path, to.join(name))?;
        }
    }
    Ok(())
}

/// Check that `python3` prints `expected` for the program in `fixture`.
fn ensure_python_prints(name: &str, fixture: &Path, expected: &str) -> TestResult {
    if !python_runs_corpus() {
        return missing_prerequisite(name, PYTHON_ORACLE);
    }
    let output = output_within(
        Command::new("python3")
            .arg("-B")
            .arg(fixture.join("main.py")),
        program_run_limit(),
        &format!("python3 on {name}"),
    )?;
    let printed = String::from_utf8(output.stdout)?;
    ensure(
        printed == expected,
        format!(
            "{name}: `stdout` is not what `python3` prints\n--- python3\n{printed}--- stdout\n{expected}"
        ),
    )
}
