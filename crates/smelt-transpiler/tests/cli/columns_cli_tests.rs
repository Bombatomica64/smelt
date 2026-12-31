//! CLI tests for the mark `@columns` on a record type.

use crate::common;

use std::{fs, process::Command};

use common::{TempProject, TestResult, ensure};

/// A list without the mark stays as it is, and a build says at which place the mark does not
/// hold and passes.
#[test]
fn a_mark_that_does_not_hold_is_a_warning() -> TestResult {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("src/main.ts"),
        include_str!("../fixtures/node-parity/record_columns_marks.ts"),
    )?;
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
    let output = Command::new(env!("CARGO_BIN_EXE_smelt"))
        .current_dir(root)
        .arg("build")
        .output()?;
    let said = String::from_utf8(output.stderr)?;
    ensure(output.status.success(), said.clone())?;
    let warnings: Vec<&str> = said
        .lines()
        .filter(|line| line.contains("warning[columns]"))
        .collect();
    ensure(
        matches!(warnings.as_slice(), [one] if one.contains("src/main.ts:10:") && one.contains("lists of `Whole` keep whole records")),
        format!("the build said: {said}"),
    )?;
    let source = fs::read_to_string(root.join("out/src/main.rs"))?;
    ensure(
        source.contains("SmeltColumns<Step>")
            && !source.contains("SmeltColumns<Edge>")
            && !source.contains("SmeltColumns<Whole>"),
        "only the lists of `Step` are stored by field",
    )
}
