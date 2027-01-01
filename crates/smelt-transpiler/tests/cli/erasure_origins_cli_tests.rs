//! CLI tests for `smelt typedness-report --erasure-origins`
//! (docs/erasure-origins.md).

#![expect(
    clippy::indexing_slicing,
    reason = "indexing a JSON value gives null where there is nothing"
)]

use crate::common;

use std::{fs, path::Path, process::Command};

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

/// Whether a run succeeded, its stdout and its stderr.
type Ran = (bool, String, String);

/// Run the report in `dir`.
fn run(dir: &Path, args: &[&str]) -> TestResult<Ran> {
    let output = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(dir)
        .args(["typedness-report", "--erasure-origins"])
        .args(args)
        .output()?;
    Ok((
        output.status.success(),
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?,
    ))
}

/// The JSON of a run that succeeds.
fn json(dir: &Path, args: &[&str]) -> TestResult<Value> {
    let (ok, stdout, stderr) = run(dir, &[args, &["--format", "json"]].concat())?;
    ensure(ok, stderr)?;
    Ok(serde_json::from_str(&stdout)?)
}

/// The value at a JSON pointer, null when there is none.
fn at<'json>(value: &'json Value, pointer: &str) -> &'json Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

/// Write `files` into a new project.
fn project(files: &[(&str, &str)]) -> TestResult<TempProject> {
    let project = TempProject::new()?;
    for (file, text) in files {
        let path = project.path().join(file);
        fs::create_dir_all(path.parent().ok_or("no parent")?)?;
        fs::write(path, text)?;
    }
    Ok(project)
}

/// A manifest over `src` with `entry`.
fn manifest(entry: &str) -> String {
    format!(
        "[project]\nname = \"app\"\nversion = \"0.1.0\"\n\n[sources]\nroots = [\"src\"]\n\
         test-globs = [\"**/*.test.ts\"]\nentries = [\"src/{entry}\"]\n\n\
         [output]\ntarget = \"dist\"\nbuild = false\n"
    )
}

/// The first loss of the use `kind` of `name` in `owner`, as
/// `stage reason line source`.
fn lost(report: &Value, (kind, owner, name): (&str, &str, &str)) -> TestResult<String> {
    let found = report["uses"]
        .as_array()
        .ok_or("no uses")?
        .iter()
        .find(|erased| erased["kind"] == kind && erased["owner"] == owner && erased["name"] == name)
        .ok_or_else(|| format!("no {kind} `{name}` in `{owner}`: {report:#}"))?;
    let origin = &report["origins"][usize::try_from(found["origin"].as_u64().ok_or("no origin")?)?];
    Ok(format!(
        "{} {} {} {}",
        origin["stage"].as_str().unwrap_or("?"),
        origin["reason"].as_str().unwrap_or("?"),
        origin["line"],
        origin["source"].as_str().unwrap_or("-"),
    ))
}

/// A TypeScript library with a test, whose losses are one before HIR, one
/// where an instance is chosen, one in an optimized body and one of the source.
const LIBRARY: &str = "\
type Swap<T> = T extends string ? number : string;
export declare function swap<T>(value: T): Swap<T>;
function none<T>(): T[] {
  return [];
}
function size<T extends string | number>(value: T): number {
  return typeof value === \"string\" ? value.length : 0;
}
interface Point {
  x: number;
}
function pick(value: unknown): Point {
  return value as Point;
}
export function use(point: Point): number {
  const empty = none();
  return empty.length + size(\"a\") + pick(point).x;
}
export function hold<R>(): number {
  const kept: R[] = [];
  return kept.length;
}
";

/// The library's manifest, sources and test.
fn library() -> TestResult<TempProject> {
    project(&[
        ("Smelt.toml", &manifest("index.ts")),
        ("src/index.ts", LIBRARY),
        (
            "src/index.test.ts",
            "import { expect, test } from \"vitest\";\nimport { use } from \"./index\";\n\
             test(\"use\", () => {\n  expect(use({ x: 1 })).toBe(2);\n});\n",
        ),
        ("src/alone.ts", "export const alone = 1;\n"),
    ])
}

/// Every use says what is written for it, what the checker says, what HIR and
/// MIR hold and what Rust gets; its origin says where the type went.
#[test]
fn a_use_has_every_representation_and_its_first_loss() -> TestResult {
    let project = library()?;
    let report = json(project.path(), &["Smelt.toml"])?;
    same(
        &lost(&report, ("value", "hold", "kept"))?
            .as_str()
            .split(' ')
            .take(3)
            .collect::<Vec<_>>(),
        &vec!["lift-gate", "erased-generic", "19"],
    )?;
    // `none` is generic; TypeScript infers `unknown` for this call of it.
    same(
        &lost(&report, ("value", "use", "empty"))?
            .as_str()
            .split(' ')
            .take(3)
            .collect::<Vec<_>>(),
        &vec!["source", "source-unknown", "16"],
    )?;
    same(
        &lost(&report, ("value", "size", "value"))?
            .as_str()
            .split(' ')
            .take(3)
            .collect::<Vec<_>>(),
        &vec!["body-use", "erased-generic", "6"],
    )?;
    same(
        &lost(&report, ("value", "pick", "value"))?,
        &"source source-unknown 12 unknown".to_owned(),
    )?;
    let given = report["uses"]
        .as_array()
        .and_then(|uses| {
            uses.iter()
                .find(|erased| erased["owner"] == "pick" && erased["name"] == "value")
        })
        .ok_or("no parameter")?;
    for (field, wanted) in [
        ("declared", "unknown"),
        ("checker", "unknown"),
        ("hir", "Unknown"),
        ("mir", "Unknown"),
        ("rust", "SmeltUnknown"),
    ] {
        same(&given[field].as_str(), &Some(wanted))?;
    }
    Ok(())
}

/// The counts are the typedness report's; the files are those of the manifest,
/// with the ones nothing reaches; the emitted Rust agrees with the plan, and
/// the conversion Smelt wrote for the cast is there without a source line.
#[test]
fn a_run_adds_up_with_the_metric_the_manifest_and_the_emitted_rust() -> TestResult {
    let project = library()?;
    let report = json(project.path(), &["Smelt.toml"])?;
    let input = &report["inputs"]["Smelt.toml"];
    let measured = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(project.path())
        .args(["typedness-report", "Smelt.toml", "--format", "json"])
        .output()?;
    let metric: Value = serde_json::from_slice(&measured.stdout)?;
    for (kind, counts) in [("value", "values"), ("read", "reads"), ("call", "calls")] {
        for class in ["concrete", "generic", "erased"] {
            let sum: u64 = input["sections"]
                .as_object()
                .ok_or("no sections")?
                .values()
                .filter_map(|section| at(section, &format!("/{kind}/{class}")).as_u64())
                .sum();
            same(
                &Some(sum),
                &at(&metric, &format!("/total/{counts}/{class}")).as_u64(),
            )?;
        }
    }
    same(
        at(input, "/intake/files"),
        &serde_json::json!({"found": 3_i32, "library": 1_i32, "test": 1_i32, "unreached": 1_i32}),
    )?;
    same(at(input, "/intake/test_cases"), &Value::from(1_i32))?;
    same(at(input, "/intake/stopped"), &Value::Null)?;
    same(at(input, "/emitted/differ"), &serde_json::json!([]))?;
    same(at(input, "/emitted/absent"), &Value::from(0_i32))?;
    let helper = at(input, "/emitted/helpers/0");
    same(
        &serde_json::json!([helper["operation"], helper["target"], helper["used_in"]]),
        &serde_json::json!(["restores", "Point", ["pick"]]),
    )
}

/// A source a frontend rejects, a package that is not there and a type the
/// checker does not find are reported apart from the measured program, and the
/// input that stopped does not keep the others from being measured.
#[test]
fn an_input_that_stops_is_reported_beside_the_others() -> TestResult {
    let project = project(&[
        (
            "good.ts",
            "export function use(value: unknown): unknown {\n  return value;\n}\n",
        ),
        (
            "rejected.py",
            "import json\n\n\ndef use() -> None:\n    print(json.dumps(1), 2j)\n",
        ),
        (
            "missing.ts",
            "import { gone } from \"no-such-package\";\nconst wrong: number = \"a\";\n\
             console.log(gone, wrong);\n",
        ),
    ])?;
    let report = json(project.path(), &["good.ts", "rejected.py", "missing.ts"])?;
    ensure(
        at(&report, "/inputs/good.ts/sections/library/value/erased")
            .as_u64()
            .is_some_and(|erased| erased > 0),
        report.to_string(),
    )?;
    let rejected = &report["inputs"]["rejected.py"];
    same(at(rejected, "/intake/stopped/stage"), &Value::from("lower"))?;
    same(at(rejected, "/intake/rejected/0/line"), &Value::from(5_i32))?;
    same(at(rejected, "/sections"), &serde_json::json!({}))?;
    let missing = &report["inputs"]["missing.ts"];
    same(
        at(missing, "/intake/missing_packages"),
        &serde_json::json!({"no-such-package": ["missing.ts"]}),
    )?;
    same(at(missing, "/intake/checker/TS2322"), &Value::from(1_i32))
}

/// A program of both languages is one input: the TypeScript side's loss and the
/// Python side's are both traced.
#[test]
fn a_program_of_both_languages_is_traced_whole() -> TestResult {
    let project = project(&[
        ("Smelt.toml", &manifest("main.ts")),
        (
            "src/main.ts",
            "import { keep } from \"./kept\";\nfunction seen(value: unknown): unknown {\n  return value;\n}\n\
             console.log(seen(keep(1)));\n",
        ),
        (
            "src/kept.py",
            "from typing import Any\n\n\ndef keep(value: int) -> int:\n    held: Any = value\n    \
             back: int = held\n    return back\n",
        ),
    ])?;
    let report = json(project.path(), &["Smelt.toml"])?;
    same(
        &lost(&report, ("value", "seen", "value"))?,
        &"source source-unknown 2 unknown".to_owned(),
    )?;
    same(
        &lost(&report, ("value", "keep", "held"))?,
        &"source explicit-any 5 Any".to_owned(),
    )
}

/// A program that asks for a module while it runs is written too: the trace
/// knows the program's modules, as the build does.
#[test]
fn a_program_with_a_dynamic_import_is_written() -> TestResult {
    let project = project(&[
        ("Smelt.toml", &manifest("main.ts")),
        (
            "src/main.ts",
            "export async function load(value: unknown): Promise<number> {\n  \
             const { size } = await import(\"./parts\");\n  return size(String(value));\n}\n\
             load(1).then((found) => console.log(found));\n",
        ),
        (
            "src/parts.ts",
            "export function size(name: string): number {\n  return name.length;\n}\n",
        ),
    ])?;
    let report = json(project.path(), &["Smelt.toml"])?;
    let input = &report["inputs"]["Smelt.toml"];
    same(at(input, "/intake/stopped"), &Value::Null)?;
    same(at(input, "/emitted/differ"), &serde_json::json!([]))?;
    same(at(input, "/emitted/absent"), &Value::from(0_i32))
}

/// Two runs are compared by what a use is, not by its line: a use whose first
/// loss was removed and that has a second one is moved, not gained.
#[test]
fn a_comparison_tells_a_gain_from_a_use_that_has_another_cause_now() -> TestResult {
    let program = |line: &str, value: &str| {
        format!(
            "{line}export function use(value: {value}, text: string): boolean {{\n  \
             const both = text ? value : JSON.parse(text);\n  return both === value;\n}}\n"
        )
    };
    let project = project(&[("a.ts", &program("", "unknown"))])?;
    let dir = project.path();
    let (ok, _, stderr) = run(dir, &["a.ts", "--format", "json", "--output", "old.json"])?;
    ensure(ok, stderr)?;

    fs::write(dir.join("a.ts"), program("// A line above.\n", "unknown"))?;
    let unchanged = json(dir, &["a.ts", "--against", "old.json"])?;
    same(at(&unchanged, "/causes"), &serde_json::json!([]))?;
    same(at(&unchanged, "/origins"), &serde_json::json!([]))?;
    same(at(&unchanged, "/moved"), &serde_json::json!([]))?;
    same(
        at(&unchanged, "/inputs/a.ts/same_sources"),
        &Value::from(false),
    )?;

    fs::write(dir.join("a.ts"), program("", "string"))?;
    let (written, _, error) = run(dir, &["a.ts", "--format", "json", "--output", "new.json"])?;
    ensure(written, error)?;
    // An earlier report is an input too, so both runs can be over.
    let changed = json(dir, &["new.json", "--against", "old.json"])?;
    let cause = at(&changed, "/causes")
        .as_array()
        .and_then(|causes| {
            causes
                .iter()
                .find(|change| change["reason"] == "source-unknown")
        })
        .ok_or_else(|| changed.to_string())?;
    same(&cause["after"], &Value::from(0_i32))?;
    let moved = at(&changed, "/moved/0");
    same(
        &serde_json::json!([at(moved, "/from/reason"), at(moved, "/to/reason")]),
        &serde_json::json!(["source-unknown", "external-type"]),
    )
}

/// A sidecar has totals: they are compared, and nothing else is made up. As an
/// input it has nothing to trace.
#[test]
fn a_sidecar_is_compared_by_its_totals_only() -> TestResult {
    let project = library()?;
    let dir = project.path();
    let measured = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(dir)
        .args(["typedness-report", "Smelt.toml", "--format", "json"])
        .output()?;
    fs::write(dir.join("smelt-typedness.json"), &measured.stdout)?;
    let compared = json(dir, &["Smelt.toml", "--against", "smelt-typedness.json"])?;
    same(at(&compared, "/totals_only"), &Value::from(true))?;
    same(at(&compared, "/causes"), &serde_json::json!([]))?;
    let values = at(&compared, "/inputs/<total>/sections/all files/value");
    same(&values["before"], &values["after"])?;

    let (ok, _, stderr) = run(dir, &["smelt-typedness.json"])?;
    ensure(!ok && stderr.contains("totals only"), stderr)
}

/// The view judges nothing: it takes no baseline.
#[test]
fn the_view_is_no_gate() -> TestResult {
    let project = library()?;
    let (ok, _, stderr) = run(project.path(), &["Smelt.toml", "--baseline", "b.json"])?;
    ensure(!ok && stderr.contains("cannot be used with"), stderr)
}
