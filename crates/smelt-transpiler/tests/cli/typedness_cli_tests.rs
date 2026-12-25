//! CLI tests for `smelt typedness-report`: the classifier on tiny programs and
//! the no-less-typed ratchet.
//!
//! Design adapted from Bun's `--aot` typedness tests (oven-sh/bun#45631),
//! `test/aot/typedness/run-typedness.ts`.

use crate::common;

use std::{fs, path::Path, process::Command};

use common::{TempProject, TestResult, ensure, tool_missing};

/// Outcome of one run: success, stdout, stderr.
type RunOutcome = (bool, String, String);

/// Run smelt in `dir`, returning (success, stdout, stderr).
fn run(dir: &Path, args: &[&str]) -> TestResult<RunOutcome> {
    let output = Command::new(env!("CARGO_BIN_EXE_smelt"))
        .current_dir(dir)
        .args(args)
        .output()?;
    Ok((
        output.status.success(),
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?,
    ))
}

/// Measure one program; return the JSON record of `prog.ts`.
fn measure(source: &str) -> TestResult<serde_json::Value> {
    let project = TempProject::new()?;
    fs::create_dir_all(project.path())?;
    fs::write(project.path().join("prog.ts"), source)?;
    let (ok, stdout, stderr) = run(
        project.path(),
        &["typedness-report", "prog.ts", "--format", "json"],
    )?;
    ensure(ok, stderr)?;
    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    Ok(report["programs"]["prog.ts"].clone())
}

/// The count of `class` (`concrete`/`generic`/`erased`) for `kind`.
fn count(record: &serde_json::Value, kind: &str, class: &str) -> u64 {
    record[kind][class].as_u64().unwrap_or(u64::MAX)
}

/// An unannotated `function` expression takes the checker's inferred return,
/// as an unannotated arrow does, so a call of it is concrete (the return was
/// erased before, which made `add(2, 3)` an erased call).
#[test]
fn unannotated_function_expression_return_is_concrete() -> TestResult {
    let record = measure(
        "const add = function (x: number, y: number) {\n  return x + y;\n};\nconst total: number = add(2, 3);\nconsole.log(total);\n",
    )?;
    ensure(count(&record, "calls", "erased") == 0, record.to_string())
}

/// A fully annotated program has no erased value, read or call.
#[test]
fn concrete_program_is_fully_typed() -> TestResult {
    let record = measure(
        "class Point {\n  x: number;\n  constructor(x: number) { this.x = x; }\n}\nfunction double(p: Point): number {\n  return p.x * 2;\n}\nconsole.log(double(new Point(2)));\n",
    )?;
    for kind in ["values", "reads", "calls"] {
        ensure(
            count(&record, kind, "erased") == 0,
            format!("{kind}: {record}"),
        )?;
    }
    ensure(count(&record, "values", "concrete") > 0, record.to_string())?;
    ensure(count(&record, "reads", "concrete") > 0, record.to_string())
}

/// A free generic function carried as a Rust generic counts as generic.
#[test]
fn generic_function_values_are_generic() -> TestResult {
    let record = measure(
        "function wrap<T>(value: T): T[] {\n  return [value];\n}\nconsole.log(wrap(1).length);\n",
    )?;
    ensure(count(&record, "values", "generic") > 0, record.to_string())?;
    ensure(count(&record, "values", "erased") == 0, record.to_string())
}

/// A generic function whose body erases values that never mention its `T`
/// (an `any[]` result, an `unknown` argument) still lifts `T`: its copies and
/// mapped copies count as generic, not erased.
#[test]
fn copies_of_a_lifted_parameter_are_generic() -> TestResult {
    let record = measure(
        "function present(value: unknown): boolean {\n  return value != null;\n}\nfunction rows<T>(array: T[][] | null | undefined): any[] {\n  if (!present(array) || !array || !array.length) {\n    return [];\n  }\n  const copied = Array.from(array, row => Array.from(row));\n  const result: any[] = [];\n  for (let i = 0; i < copied.length; i++) {\n    result.push(copied[i].length);\n  }\n  return result;\n}\nconsole.log(rows([[1, 2]]).join(\",\"));\n",
    )?;
    ensure(count(&record, "values", "generic") >= 4, record.to_string())
}

/// `unknown` and `any` values are erased, and so is a read through them.
#[test]
fn unknown_values_are_erased() -> TestResult {
    let record = measure(
        "function first(xs: any[]): unknown {\n  return xs[0];\n}\nconsole.log(first([1]));\n",
    )?;
    ensure(count(&record, "values", "erased") > 0, record.to_string())?;
    ensure(count(&record, "reads", "erased") == 1, record.to_string())
}

/// A program that becomes less typed fails `--fail-on-regression` naming the
/// program and kind; `--update-baseline` keeps its old record; a more typed
/// program passes and is re-snapshotted.
#[test]
fn ratchet_rejects_less_typed_programs() -> TestResult {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir)?;
    let typed = "function f(x: number): number {\n  return x + 1;\n}\nconsole.log(f(1));\n";
    let erased = "function f(x: unknown): unknown {\n  return x;\n}\nconsole.log(f(1));\n";
    let report = |flag: &str| {
        run(
            dir,
            &[
                "typedness-report",
                "prog.ts",
                "--baseline",
                "base.json",
                flag,
            ],
        )
    };
    fs::write(dir.join("prog.ts"), typed)?;
    let (ok, _, stderr) = report("--update-baseline")?;
    ensure(ok, stderr)?;
    let snapshot = fs::read_to_string(dir.join("base.json"))?;

    fs::write(dir.join("prog.ts"), erased)?;
    let (ok, _, stderr) = report("--fail-on-regression")?;
    ensure(!ok, "a less typed program passed the ratchet")?;
    ensure(
        stderr.contains("prog.ts: values: erased 0 -> "),
        stderr.clone(),
    )?;
    // Without --fail-on-regression the report is advisory.
    let (ok, stdout, _) = run(
        dir,
        &["typedness-report", "prog.ts", "--baseline", "base.json"],
    )?;
    ensure(
        ok && stdout.contains("Less typed than the baseline"),
        stdout,
    )?;
    // The update refuses to snapshot the regression.
    let (ok, _, stderr) = report("--update-baseline")?;
    ensure(ok, stderr)?;
    ensure(
        fs::read_to_string(dir.join("base.json"))? == snapshot,
        "regression was snapshotted",
    )?;

    fs::write(dir.join("prog.ts"), typed)?;
    let (ok, _, stderr) = report("--fail-on-regression")?;
    ensure(ok, stderr)
}

/// A baseline program that stops being measured fails the gate, survives
/// `--update-baseline`, and only `--retire-program` lets it go.
#[test]
fn ratchet_rejects_a_vanished_program() -> TestResult {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir)?;
    let source = "const n: number = 2;\nconsole.log(n);\n";
    fs::write(dir.join("kept.ts"), source)?;
    fs::write(dir.join("gone.ts"), source)?;
    let baseline = ["--baseline", "base.json"];
    let (ok, _, stderr) = run(
        dir,
        &[
            "typedness-report",
            "kept.ts",
            "gone.ts",
            baseline[0],
            baseline[1],
            "--update-baseline",
        ],
    )?;
    ensure(ok, stderr)?;

    let gate = [
        "typedness-report",
        "kept.ts",
        baseline[0],
        baseline[1],
        "--fail-on-regression",
    ];
    let (ok, _, stderr) = run(dir, &gate)?;
    ensure(!ok, "a vanished program passed the ratchet")?;
    ensure(stderr.contains("gone.ts"), stderr.clone())?;

    let (ok, _, stderr) = run(
        dir,
        &[
            "typedness-report",
            "kept.ts",
            baseline[0],
            baseline[1],
            "--update-baseline",
        ],
    )?;
    ensure(ok, stderr)?;
    let (ok, _, _) = run(dir, &gate)?;
    ensure(!ok, "--update-baseline erased a vanished program")?;

    let retire = ["--retire-program", "gone.ts"];
    let (ok, _, stderr) = run(dir, &[&gate[..], &retire[..]].concat())?;
    ensure(ok, stderr)?;
    let (ok, _, stderr) = run(
        dir,
        &[
            "typedness-report",
            "kept.ts",
            baseline[0],
            baseline[1],
            "--update-baseline",
            retire[0],
            retire[1],
        ],
    )?;
    ensure(ok, stderr)?;
    let (ok, _, stderr) = run(dir, &gate)?;
    ensure(ok, stderr)
}

/// The `SmeltUnknown` gate fails on a scan that cannot judge its baseline: no
/// file at all, or far fewer files than the baseline covered. Neither scan
/// rewrites the baseline, and a scan of the same corpus still passes.
#[test]
fn unknown_gate_rejects_a_scan_that_lost_its_corpus() -> TestResult {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir.join("src"))?;
    let snapshot =
        "{\"version\":1,\"files_scanned\":5,\"total\":0,\"category_totals\":{},\"shapes\":[]}";
    fs::write(dir.join("base.json"), snapshot)?;
    let gate = [
        "smelt-unknown-report",
        "src",
        "--baseline",
        "base.json",
        "--fail-on-regression",
    ];

    let (ok, _, stderr) = run(dir, &gate)?;
    ensure(!ok, "a scan of no file passed the gate")?;
    ensure(stderr.contains("no generated Rust file"), stderr.clone())?;

    fs::write(dir.join("src/one.rs"), "fn main() {}\n")?;
    let (ok, _, stderr) = run(dir, &gate)?;
    ensure(!ok, "a scan of one file in five passed the gate")?;
    ensure(stderr.contains("drop of more than"), stderr.clone())?;
    let (ok, _, stderr) = run(
        dir,
        &[
            "smelt-unknown-report",
            "src",
            "--baseline",
            "base.json",
            "--update-baseline",
        ],
    )?;
    ensure(ok, stderr)?;
    ensure(
        fs::read_to_string(dir.join("base.json"))? == snapshot,
        "a lost corpus was snapshotted",
    )?;

    for name in ["two", "three", "four", "five"] {
        fs::write(dir.join("src").join(format!("{name}.rs")), "fn main() {}\n")?;
    }
    let (ok, _, stderr) = run(dir, &gate)?;
    ensure(ok, stderr)
}

/// `smelt build` writes a sidecar the report reads from the output directory.
#[test]
fn build_writes_a_typedness_sidecar() -> TestResult {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir)?;
    fs::write(
        dir.join("main.ts"),
        "const n: number = 2;\nconsole.log(n * 3);\n",
    )?;
    fs::write(
        dir.join("Smelt.toml"),
        "[project]\nname = \"typedness-cli\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"main.ts\"]\n\n[output]\ntarget = \"out\"\n",
    )?;
    let (ok, _, stderr) = run(dir, &["build"])?;
    ensure(ok, stderr)?;
    let (ok, stdout, stderr) = run(dir, &["typedness-report", "out/src", "--format", "json"])?;
    ensure(ok, stderr)?;
    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    let record = &report["programs"]["main.ts"];
    ensure(count(record, "values", "erased") == 0, stdout.clone())?;
    ensure(count(record, "values", "concrete") > 0, stdout)
}

/// An input the report cannot measure stops it with an error naming the input,
/// instead of being recorded as `null` and passing: a source that fails to
/// lower, and a file of no supported kind.
#[test]
fn an_unmeasurable_input_fails_loudly() -> TestResult {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir)?;
    // `eval` has no static meaning, so lowering rejects it.
    fs::write(dir.join("broken.ts"), "console.log(eval(\"1\"));\n")?;
    fs::write(dir.join("notes.txt"), "not a program\n")?;
    fs::write(dir.join("fine.ts"), "console.log(1);\n")?;
    for input in ["broken.ts", "notes.txt"] {
        let (ok, stdout, stderr) = run(
            dir,
            &["typedness-report", "fine.ts", input, "--format", "json"],
        )?;
        ensure(!ok, format!("{input} passed: {stdout}"))?;
        ensure(
            stderr.contains(&format!("cannot measure `{input}`")),
            format!("{input}: {stderr}"),
        )?;
        ensure(!stdout.contains("null"), format!("{input}: {stdout}"))?;
    }
    // `--update-baseline` never snapshots an unmeasurable program either.
    let baseline = dir.join("baseline.json");
    let (ok, _, _) = run(
        dir,
        &[
            "typedness-report",
            "fine.ts",
            "broken.ts",
            "--baseline",
            "baseline.json",
            "--update-baseline",
        ],
    )?;
    ensure(!ok && !baseline.exists(), "a baseline was written")
}

/// A manifest is recognised by its `.toml` extension, not only by the exact
/// name `Smelt.toml`.
#[test]
fn a_manifest_of_any_name_is_lowered_as_a_manifest() -> TestResult {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir)?;
    fs::write(
        dir.join("main.ts"),
        "const n: number = 2;\nconsole.log(n * 3);\n",
    )?;
    fs::write(
        dir.join("Smelt-alt.toml"),
        "[project]\nname = \"typedness-alt\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"main.ts\"]\n\n[output]\ntarget = \"out\"\n",
    )?;
    let (ok, stdout, stderr) = run(
        dir,
        &["typedness-report", "Smelt-alt.toml", "--format", "json"],
    )?;
    ensure(ok, stderr)?;
    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    let programs = report.get("programs").cloned().unwrap_or_default();
    let record = programs.get("main.ts").cloned().unwrap_or_default();
    ensure(count(&record, "values", "concrete") > 0, stdout.clone())?;
    ensure(programs.get("Smelt-alt.toml").is_none(), stdout)
}

/// A source file is measured as `smelt build` emits it: its definition-time
/// code runs (a property's setter is one), and nothing is left beside it.
#[test]
fn a_source_file_is_measured_as_a_build_emits_it() -> TestResult {
    if tool_missing("typedness of a source file", &["bwrap", "python3"])? {
        return Ok(());
    }
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir.join("shapes"))?;
    fs::write(dir.join("shapes/units.py"), "SCALE = 2\n")?;
    fs::write(
        dir.join("shapes/main.py"),
        "from typing import Any\n\nfrom units import SCALE\n\n\nclass Box:\n    def __init__(self) -> None:\n        self.held: list[Any] = []\n\n    @property\n    def size(self) -> int:\n        return len(self.held) * SCALE\n\n    @size.setter\n    def size(self, value: int) -> None:\n        self.held.append(value)\n\n\nbox = Box()\nbox.size = 4\nprint(box.size)\n",
    )?;
    let (ok, stdout, stderr) = run(
        dir,
        &["typedness-report", "shapes/main.py", "--format", "json"],
    )?;
    ensure(ok, stderr)?;
    let left = fs::read_dir(dir.join("shapes"))?.count();
    ensure(left == 2, format!("{left} files beside the program, not 2"))?;
    let measured: serde_json::Value = serde_json::from_str(&stdout)?;
    fs::write(
        dir.join("shapes/Smelt.toml"),
        "[project]\nname = \"shapes\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"main.py\"]\n\n[output]\ntarget = \"dist\"\nbuild = false\n",
    )?;
    let (built, _, errors) = run(&dir.join("shapes"), &["build"])?;
    ensure(built, errors)?;
    let sidecar = fs::read_to_string(dir.join("shapes/dist/smelt-typedness.json"))?;
    let emitted: serde_json::Value = serde_json::from_str(&sidecar)?;
    ensure(
        measured["total"] == emitted["total"] && !measured["total"].is_null(),
        format!(
            "measured {}\nemitted  {}",
            measured["total"], emitted["total"]
        ),
    )
}
