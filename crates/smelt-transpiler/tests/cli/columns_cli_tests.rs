//! CLI tests for the mark `@columns` on a record type.

use crate::common;

use std::{fs, process::Command};

use common::{TempProject, TestResult, ensure};

/// Builds a project of the one module `main`, and answers it with what the build said.
fn build(main: &str) -> TestResult<(TempProject, String)> {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/main.ts"), main)?;
    fs::write(
        root.join("Smelt.toml"),
        r#"[project]
name = "marks"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "out"
build = false
"#,
    )?;
    let output = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(root)
        .arg("build")
        .output()?;
    let said = String::from_utf8(output.stderr)?;
    ensure(output.status.success(), said.clone())?;
    Ok((project, said))
}

/// A list without the mark stays as it is, and a build says at which place the mark does not
/// hold and passes.
#[test]
fn a_mark_that_does_not_hold_is_a_warning() -> TestResult {
    let (project, said) = build(include_str!(
        "../fixtures/node-parity/record_columns_marks.ts"
    ))?;
    let warnings: Vec<&str> = said
        .lines()
        .filter(|line| line.contains("warning[columns]"))
        .collect();
    ensure(
        matches!(warnings.as_slice(), [one] if one.contains("src/main.ts:10:") && one.contains("lists of `Whole` keep whole records")),
        format!("the build said: {said}"),
    )?;
    let source = fs::read_to_string(project.path().join("out/src/main.rs"))?;
    ensure(
        source.contains("SmeltColumns<Step>")
            && !source.contains("SmeltColumns<Edge>")
            && !source.contains("SmeltColumns<Whole>"),
        "only the lists of `Step` are stored by field",
    )
}

/// A mark that does not hold changes nothing but the warnings: the program is the one that
/// the same source without marks gives, and that one builds without a word about columns.
#[test]
fn a_mark_that_does_not_hold_changes_no_code() -> TestResult {
    let marked = include_str!("../fixtures/node-parity/record_columns_kept_whole.ts");
    let marks = marked.matches("/** @columns */").count();
    let (with, said) = build(marked)?;
    let (without, silent) = build(&marked.replace("/** @columns */", ""))?;
    ensure(
        said.matches("warning[columns]").count() == marks,
        format!("{marks} marks do not hold, and the build said: {said}"),
    )?;
    ensure(!silent.contains("columns"), silent)?;
    for file in ["src/main.rs", "Cargo.toml"] {
        let read =
            |project: &TempProject| fs::read_to_string(project.path().join("out").join(file));
        ensure(
            read(&with)? == read(&without)?,
            format!("a mark that does not hold changes {file}"),
        )?;
    }
    Ok(())
}
