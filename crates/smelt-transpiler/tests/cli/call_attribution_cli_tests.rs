//! CLI tests for `smelt typedness-report --call-attribution`.

use crate::common;

use std::{collections::BTreeMap, fs, path::Path, process::Command};

use common::{TempProject, TestResult, ensure, ensure_eq};
use serde_json::Value;

/// Fails the test when `actual` is not `expected`, showing both.
fn same<T: PartialEq + std::fmt::Debug>(actual: &T, expected: &T) -> TestResult {
    ensure_eq(
        actual,
        expected,
        format!("{actual:#?}\nis not\n{expected:#?}"),
    )
}

/// Outcome of one run: success, stdout, stderr.
type RunOutcome = (bool, String, String);

/// Run `smelt typedness-report` in `dir`.
fn report(dir: &Path, args: &[&str]) -> TestResult<RunOutcome> {
    let output = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(dir)
        .arg("typedness-report")
        .args(args)
        .output()?;
    Ok((
        output.status.success(),
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?,
    ))
}

/// The value at a JSON pointer, null when there is none.
fn at<'json>(value: &'json Value, pointer: &str) -> &'json Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

/// A successful run's JSON.
fn json(dir: &Path, args: &[&str]) -> TestResult<Value> {
    let (ok, stdout, stderr) = report(dir, &[args, &["--format", "json"]].concat())?;
    ensure(ok, stderr)?;
    Ok(serde_json::from_str(&stdout)?)
}

/// An application taking in a package, with a test and a second area.
fn project() -> TestResult<TempProject> {
    let project = TempProject::new()?;
    let dir = project.path();
    for (file, text) in [
        (
            "app/src/main.ts",
            "import { size } from \"sizes\";\nimport { twice } from \"./old/twice\";\n\
             function total(): number {\n  return size(\"abc\") + twice(2);\n}\nconsole.log(total());\n",
        ),
        (
            "app/src/old/twice.ts",
            "function add(a: number, b: number): number {\n  return a + b;\n}\n\
             export function twice(value: number): number {\n  return add(value, value);\n}\n",
        ),
        (
            "app/src/main.test.ts",
            "import { expect, test } from \"vitest\";\nimport { twice } from \"./old/twice\";\n\
             test(\"twice\", () => {\n  expect(twice(2)).toBe(4);\n});\n",
        ),
        (
            "sizes/src/index.ts",
            "function text(value: unknown): string {\n  return String(value);\n}\n\
             export function size(value: unknown): number {\n  return text(value).length;\n}\n",
        ),
        (
            "app/Smelt.toml",
            "[project]\nname = \"app\"\nversion = \"0.1.0\"\n\n[sources]\nroots = [\"src\"]\n\
             test-globs = [\"**/*.test.ts\"]\nentries = [\"src/main.ts\"]\n\n\
             [packages.sizes]\npath = \"../sizes\"\n\n\
             [output]\ntarget = \"dist\"\nbuild = false\n",
        ),
    ] {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().ok_or("no parent")?)?;
        fs::write(path, text)?;
    }
    Ok(project)
}

/// The calls of a JSON report.
fn calls(report: &Value) -> TestResult<&Vec<Value>> {
    Ok(report
        .get("calls")
        .and_then(Value::as_array)
        .ok_or("no calls")?)
}

/// Calls into functions, as `section: file owner -> name definition`.
fn static_calls(report: &Value) -> TestResult<Vec<String>> {
    let mut lines = calls(report)?
        .iter()
        .filter(|call| call["kind"] == "static")
        .map(|call| {
            let text = |value: &Value| value.as_str().unwrap_or("?").to_owned();
            format!(
                "{}: {} {} -> {} {}",
                text(&call["section"]),
                text(&call["file"]),
                text(&call["owner"]),
                text(at(call, "/target/name")),
                text(at(call, "/target/definition")),
            )
        })
        .filter(|line| {
            ["size", "twice", "text", "add"]
                .iter()
                .any(|name| line.contains(&format!("-> {name} ")))
        })
        .collect::<Vec<_>>();
    lines.sort();
    lines.dedup();
    Ok(lines)
}

/// The program's own code, the package's and the tests are three sections, a
/// group divides them, and every section's counted calls add up to the
/// typedness report's.
#[test]
fn sections_tell_whose_code_makes_a_call() -> TestResult {
    let project = project()?;
    let dir = project.path().join("app");
    let attributed = json(&dir, &["Smelt.toml", "--call-attribution"])?;
    same(
        &static_calls(&attributed)?,
        &[
            "application: src/main.ts total -> size erased",
            "application: src/main.ts total -> twice concrete",
            "application: src/old/twice.ts twice -> add concrete",
            "library: sizes/src/index.ts size -> text erased",
            "test: src/main.test.ts test_twice -> twice concrete",
        ]
        .map(str::to_owned)
        .to_vec(),
    )?;

    let mut counted: BTreeMap<String, u64> = BTreeMap::new();
    for call in calls(&attributed)? {
        if let Some(class) = call["counted"].as_str() {
            *counted.entry(class.to_owned()).or_default() += 1;
        }
    }
    let measured = json(&dir, &["Smelt.toml"])?;
    for class in ["concrete", "generic", "erased"] {
        same(
            &Some(counted.get(class).copied().unwrap_or(0)),
            &at(&measured, &format!("/total/calls/{class}")).as_u64(),
        )?;
    }

    let grouped = json(
        &dir,
        &[
            "Smelt.toml",
            "--call-attribution",
            "--group",
            "old=src/old/**",
            "--function",
            "twice",
        ],
    )?;
    same(
        &static_calls(&grouped)?,
        &[
            "application: old: src/old/twice.ts twice -> add concrete",
            "application: ungrouped: src/main.ts total -> twice concrete",
            "test: ungrouped: src/main.test.ts test_twice -> twice concrete",
        ]
        .map(str::to_owned)
        .to_vec(),
    )
}

/// A sidecar records totals only: they are shown as totals, with no call, no
/// section and no reason made up for them.
#[test]
fn a_sidecar_is_never_broken_down() -> TestResult {
    let project = project()?;
    let dir = project.path().join("app");
    let measured = json(&dir, &["Smelt.toml"])?;
    fs::write(
        dir.join("smelt-typedness.json"),
        serde_json::to_string(&measured)?,
    )?;
    let args = ["smelt-typedness.json", "--call-attribution"];
    let attributed = json(&dir, &args)?;
    ensure(calls(&attributed)?.is_empty(), attributed.to_string())?;
    same(
        at(&attributed, "/aggregate_only/0/calls"),
        at(&measured, "/total/calls"),
    )?;
    let (ok, markdown, stderr) = report(&dir, &args)?;
    ensure(ok, stderr)?;
    ensure(markdown.contains("totals only"), markdown.clone())?;
    ensure(!markdown.contains("## "), markdown)
}

/// The view explains; it does not judge. It takes no baseline, and the default
/// report says nothing of it.
#[test]
fn the_view_is_no_gate() -> TestResult {
    let project = project()?;
    let dir = project.path().join("app");
    let (ok, _, stderr) = report(
        &dir,
        &["Smelt.toml", "--call-attribution", "--baseline", "b.json"],
    )?;
    ensure(!ok && stderr.contains("cannot be used with"), stderr)?;
    let (_, default_report, _) = report(&dir, &["Smelt.toml"])?;
    ensure(
        default_report.contains("# Typedness report") && !default_report.contains("ttribution"),
        default_report,
    )
}
