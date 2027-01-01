//! CLI tests for erasure reasons: severities, diagnostics, the
//! `smelt-erasure.json` sidecar and its section in `smelt-unknown-report`.
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631),
//! `src/sema/aot_rules.rs` (allow/warn/deny rules) and
//! `docs/bundler/aot-adoption.mdx`.

use crate::common;

use std::{fs, path::Path, process::Command};

use common::{TempProject, TestResult, ensure, smelt_in};

/// A program erasing one value per reason class: an `any` parameter
/// (avoidable, line 1 col 18) and `JSON.parse` (legitimate, line 4).
const PROGRAM: &str = "function show(x: any): void {\n  console.log(x);\n}\nconst data = JSON.parse('{\"a\":1}');\nshow(data);\n";

/// Write a one-file project with the given extra manifest text.
fn project(extra_manifest: &str) -> TestResult<TempProject> {
    let project = TempProject::new()?;
    fs::create_dir_all(project.path())?;
    fs::write(project.path().join("main.ts"), PROGRAM)?;
    fs::write(
        project.path().join("Smelt.toml"),
        format!(
            "[project]\nname = \"erasure-cli\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"main.ts\"]\n\n[output]\ntarget = \"out\"\n{extra_manifest}"
        ),
    )?;
    Ok(project)
}

/// Outcome of one run: success, stdout, stderr.
type RunOutcome = (bool, String, String);

/// Run smelt in `dir`, returning (success, stdout, stderr).
fn run(dir: &Path, args: &[&str]) -> TestResult<RunOutcome> {
    let output = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(dir)
        .args(args)
        .output()?;
    Ok((
        output.status.success(),
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?,
    ))
}

/// By default every reason is `allow`: nothing is printed, the build passes,
/// and the sidecar still records both decisions with their classes.
#[test]
fn allow_is_silent_and_the_sidecar_records_everything() -> TestResult {
    let project = project("")?;
    let (ok, _, stderr) = run(project.path(), &["build"])?;
    ensure(ok, format!("build failed: {stderr}"))?;
    ensure(
        !stderr.contains("erasure/"),
        format!("unexpected diagnostics: {stderr}"),
    )?;
    let sidecar = fs::read_to_string(project.path().join("out/smelt-erasure.json"))?;
    let json: serde_json::Value = serde_json::from_str(&sidecar)?;
    let records = json["records"].as_array().ok_or("records")?;
    let any = records
        .iter()
        .find(|record| record["reason"] == "explicit-any")
        .ok_or("explicit-any record")?;
    ensure(
        any["file"] == "main.ts" && any["line"] == 1_u64 && any["column"] == 18_u64,
        format!("{any}"),
    )?;
    ensure(any["class"] == "avoidable", format!("{any}"))?;
    let external = records
        .iter()
        .find(|record| record["reason"] == "external-type")
        .ok_or("external-type record")?;
    ensure(
        external["line"] == 4_u64 && external["class"] == "legitimate",
        format!("{external}"),
    )?;
    Ok(())
}

/// A manifest `warn` prints the diagnostic and the build still passes.
#[test]
fn manifest_warn_prints_and_passes() -> TestResult {
    let project = project("\n[erasure]\nexplicit-any = \"warn\"\n")?;
    let (ok, _, stderr) = run(project.path(), &["build"])?;
    ensure(ok, format!("build failed: {stderr}"))?;
    ensure(
        stderr.contains("warning[erasure/explicit-any]: main.ts:1:18: "),
        format!("missing warning: {stderr}"),
    )?;
    ensure(
        !stderr.contains("external-type"),
        format!("allowed reason printed: {stderr}"),
    )
}

/// A CLI `deny` fails both `build` and `check`, overriding the manifest.
#[test]
fn cli_deny_fails_build_and_check() -> TestResult {
    let project = project("\n[erasure]\nexplicit-any = \"allow\"\n")?;
    for command in ["build", "check"] {
        let (ok, _, stderr) = run(project.path(), &[command, "--erasure", "explicit-any=deny"])?;
        ensure(!ok, format!("{command} passed despite deny"))?;
        ensure(
            stderr.contains("error[erasure/explicit-any]: main.ts:1:18: "),
            format!("{command}: missing error: {stderr}"),
        )?;
    }
    Ok(())
}

/// `check --message-format json` carries erasure diagnostics with severity.
#[test]
fn json_check_includes_severity() -> TestResult {
    let project = project("")?;
    let stdout = smelt_in(
        project.path(),
        &[
            "check",
            "--message-format",
            "json",
            "--erasure",
            "external-type=warn",
        ],
    )?;
    let json: serde_json::Value = serde_json::from_str(&stdout)?;
    let diagnostics = json.as_array().ok_or("array")?;
    ensure(
        diagnostics.iter().any(|diagnostic| {
            diagnostic["code"] == "erasure/external-type"
                && diagnostic["severity"] == "warning"
                && diagnostic["line"] == 4_u64
        }),
        format!("missing diagnostic: {stdout}"),
    )?;
    ensure(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic["code"] != "erasure/explicit-any"),
        format!("allowed reason reported: {stdout}"),
    )
}

/// A type parameter the backend erases at a call site is recorded as
/// `erased-generic` with the parameter name, attributed to the source file.
#[test]
fn backend_records_erased_generics() -> TestResult {
    let project = project("")?;
    // Old fixtures: a plain `pick<T>` method, then an OVERRIDDEN one, which
    // the backend erased. Both are now Rust generics (`fn pick<T>`; an
    // override, abstract or not, is reached through the polymorphic class
    // handle, `codegen::class_polymorphism`). The backend still erases a
    // generic where a call site cannot instantiate it: `firstOf()` passes no
    // rest item, so nothing names its `T`. (`firstOf(1, 2)`, the call here
    // before, binds `T` to the number its rest list holds.) The requirement is
    // unchanged: a backend erasure names its reason.
    //
    // The detail is the demotion-reason report. Old requirement: the detail
    // was the bare parameter name (`T`), which could not say whose `T` was
    // demoted or why. New requirement: it names the owner and the refusal:
    // the callee's `T` left unbound at its caller, and the gate's reason for
    // a function's own parameter (bounded, or no inference source).
    //
    // Old requirement: `make<R>(): R[]` erased `R` with no inference source.
    // New requirement: a parameter only the return names is pinned from each
    // call's destination (`make::<f64>()`), so `make` records nothing; one
    // the signature does not name at all (`hold`) still has no inference
    // source.
    //
    // Old requirement: a call whose destination leaves the return-only
    // parameter open (`const opened = open()`) erased `open` for every caller.
    // New requirement: `open` stays generic and that call alone names
    // `unknown`, the type TypeScript infers there, recorded where it is.
    //
    // Old fixture: `sizeOf<T extends { size: number }>`. An object type written
    // in place is a struct now, so its bound lifts to a trait like a named
    // one. A bound that is a union still has no trait. The requirement is
    // unchanged.
    fs::write(
        project.path().join("main.ts"),
        "function firstOf<T>(...xs: T[]): T {\n  return xs[0];\n}\nconsole.log(firstOf());\nfunction sizeOf<T extends { size: number } | string>(x: T): number {\n  return typeof x === \"string\" ? x.length : x.size;\n}\nconsole.log(sizeOf({ size: 3 }));\nfunction make<R>(): R[] {\n  return [];\n}\nconsole.log(make<number>().length);\nfunction hold<R>(): number {\n  const xs: R[] = [];\n  return xs.length;\n}\nconsole.log(hold<string>());\nfunction open<R>(): R[] {\n  return [];\n}\nconst opened = open();\nconsole.log(opened.length);\n",
    )?;
    let (ok, _, stderr) = run(project.path(), &["build"])?;
    ensure(ok, stderr)?;
    let sidecar = fs::read_to_string(project.path().join("out/smelt-erasure.json"))?;
    let json: serde_json::Value = serde_json::from_str(&sidecar)?;
    let records = json
        .get("records")
        .and_then(serde_json::Value::as_array)
        .ok_or("records")?;
    for detail in [
        "T of callee first_of: unbound at this caller",
        "T of size_of: bounded parameter without a liftable bound trait",
        "R of hold: no inference source in the emitted signature",
    ] {
        ensure(
            records.iter().any(|record| {
                record.get("reason").and_then(serde_json::Value::as_str) == Some("erased-generic")
                    && record.get("origin").and_then(serde_json::Value::as_str) == Some("backend")
                    && record.get("detail").and_then(serde_json::Value::as_str) == Some(detail)
                    && record.get("file").and_then(serde_json::Value::as_str) == Some("main.ts")
            }),
            format!("no erased-generic record `{detail}`: {sidecar}"),
        )?;
    }
    ensure(
        !records.iter().any(|record| {
            record
                .get("detail")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|detail| detail.contains(" of make:") || detail.contains(" of open:"))
        }),
        format!("a return-only `R` is erased: {sidecar}"),
    )?;
    ensure(
        records.iter().any(|record| {
            record.get("reason").and_then(serde_json::Value::as_str) == Some("source-unknown")
                && record.get("line").and_then(serde_json::Value::as_u64) == Some(21)
        }),
        format!("no record of the `unknown` that `open()` is called at: {sidecar}"),
    )?;
    Ok(())
}

/// An unknown reason name is rejected.
#[test]
fn unknown_reason_is_rejected() -> TestResult {
    let project = project("")?;
    let (ok, _, stderr) = run(project.path(), &["build", "--erasure", "no-such=warn"])?;
    ensure(!ok && stderr.contains("unknown erasure reason"), stderr)
}

/// `smelt-unknown-report` reads the sidecar beside the scanned `src/` and
/// explains avoidable erasure by reason and source line.
#[test]
fn unknown_report_reads_the_sidecar() -> TestResult {
    let project = project("")?;
    let (ok, _, stderr) = run(project.path(), &["build"])?;
    ensure(ok, stderr)?;
    let markdown = smelt_in(project.path(), &["smelt-unknown-report", "out/src"])?;
    ensure(
        markdown.contains("## Avoidable erasure by reason and source line"),
        markdown.clone(),
    )?;
    ensure(
        markdown.contains("| `main.ts:1` | `explicit-any` |"),
        markdown.clone(),
    )?;
    let json = smelt_in(
        project.path(),
        &["smelt-unknown-report", "out/src", "--format", "json"],
    )?;
    let report: serde_json::Value = serde_json::from_str(&json)?;
    ensure(
        report["erasure"]["avoidable"].as_u64() >= Some(1),
        json.clone(),
    )?;
    // The legitimate JSON.parse decision is counted by reason but never
    // listed among the avoidable lines.
    let lines = report["erasure"]["avoidable_lines"]
        .as_array()
        .ok_or("lines")?;
    ensure(
        lines.iter().all(|line| line["reason"] != "external-type"),
        json,
    )
}

/// A closure whose return the checker infers as `any` records `explicit-any`,
/// not `missing-annotation`: the return is not missing, it is the author's
/// `any` flowing out of the body (`return target(...args)` with `target:
/// any`). Old requirement: such a closure recorded `missing-annotation`
/// (#534 found the shared function-expression path declining the checker's
/// `any`). New requirement: the record names the `any` that decided it. Both
/// reasons are avoidable, so the record moves between avoidable pools and
/// the avoidable total is unchanged. A closure whose return the checker
/// cannot name at all (here none) would keep `missing-annotation`.
#[test]
fn checker_inferred_any_closure_return_is_explicit_any() -> TestResult {
    let project = TempProject::new()?;
    fs::create_dir_all(project.path())?;
    fs::write(
        project.path().join("main.ts"),
        "function keep(callback: any): any {\n  return callback;\n}\nfunction forward(target: any): any {\n  return keep(function (...args: number[]) {\n    return target(...args);\n  });\n}\nconsole.log(forward((a: number) => a + 1)(2));\n",
    )?;
    fs::write(
        project.path().join("Smelt.toml"),
        "[project]\nname = \"erasure-any-return\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"main.ts\"]\n\n[output]\ntarget = \"out\"\n",
    )?;
    let (ok, _, stderr) = run(project.path(), &["build"])?;
    ensure(ok, format!("build failed: {stderr}"))?;
    let sidecar = fs::read_to_string(project.path().join("out/smelt-erasure.json"))?;
    let json: serde_json::Value = serde_json::from_str(&sidecar)?;
    let records = json
        .get("records")
        .and_then(serde_json::Value::as_array)
        .ok_or("records")?;
    let returns: Vec<_> = records
        .iter()
        .filter(|record| record["detail"] == "function expression return")
        .collect();
    ensure(
        !returns.is_empty()
            && returns
                .iter()
                .all(|record| record["reason"] == "explicit-any"),
        format!("function expression return records: {returns:?}"),
    )?;
    Ok(())
}

/// The value at `path`, `null` when absent.
fn at<'json>(json: &'json serde_json::Value, path: &[&str]) -> &'json serde_json::Value {
    path.iter()
        .try_fold(json, |value, key| value.get(*key))
        .unwrap_or(&serde_json::Value::Null)
}

/// The number at `path`, zero when absent.
fn number(json: &serde_json::Value, path: &[&str]) -> u64 {
    at(json, path).as_u64().unwrap_or(0)
}

/// Read a JSON file of `project`.
fn read_json(project: &TempProject, path: &str) -> TestResult<serde_json::Value> {
    Ok(serde_json::from_str(&fs::read_to_string(
        project.path().join(path),
    )?)?)
}

/// Rewrite a JSON file of `project` without its top-level `key`, as a smelt
/// that did not record it would have written it.
fn forget_key(project: &TempProject, path: &str, key: &str) -> TestResult {
    let mut json = read_json(project, path)?;
    json.as_object_mut()
        .and_then(|object| object.remove(key))
        .ok_or("the key is recorded")?;
    fs::write(project.path().join(path), json.to_string())?;
    Ok(())
}

/// The fixture's test file. Its name is no test name, so only the manifest can
/// tell it from a library file.
const TEST_FILE: &str = "src/extra/checks.ts";

/// Two library files and [`TEST_FILE`], which `test-globs` selects, built.
///
/// `size` is bounded by a union, which no trait stands for, so its `T` is
/// erased for a reason other than the source's own `any`.
fn library_and_test_project() -> TestResult<TempProject> {
    let project = TempProject::new()?;
    let src = project.path().join("src");
    fs::create_dir_all(src.join("extra"))?;
    fs::write(
        src.join("index.ts"),
        "export { other } from \"./extra/other\";\nexport function keep(x: any): any {\n  return x;\n}\nexport function size<T extends { size: number } | string>(x: T): number {\n  return typeof x === \"string\" ? x.length : x.size;\n}\n",
    )?;
    fs::write(
        src.join("extra/other.ts"),
        "export function other(y: any): void {\n  console.log(y);\n}\n",
    )?;
    fs::write(
        project.path().join(TEST_FILE),
        "import { expect, test } from \"vitest\";\nimport { keep, size } from \"../index\";\ntest(\"keep\", () => {\n  const held: any = keep(1);\n  expect(held).toBe(1);\n  expect(size({ size: 2 })).toBe(2);\n});\n",
    )?;
    fs::write(
        project.path().join("Smelt.toml"),
        "[project]\nname = \"split-cli\"\nversion = \"0.1.0\"\n\n[sources]\nroots = [\"src\"]\nentries = [\"src/index.ts\"]\ntest-globs = [\"extra/checks.ts\"]\n\n[output]\ntarget = \"out\"\n",
    )?;
    let (ok, _, stderr) = run(project.path(), &["build", "--allow-type-errors"])?;
    ensure(ok, format!("build failed: {stderr}"))?;
    Ok(project)
}

/// Avoidable records of the test file (`test`) or of the other files, without
/// the `explicit-any` ones when `except_any`.
fn avoidable_records(sidecar: &serde_json::Value, test: bool, except_any: bool) -> usize {
    at(sidecar, &["records"]).as_array().map_or(0, |records| {
        records
            .iter()
            .filter(|record| (at(record, &["file"]) == TEST_FILE) == test)
            .filter(|record| at(record, &["class"]) == "avoidable")
            .filter(|record| !except_any || at(record, &["reason"]) != "explicit-any")
            .count()
    })
}

/// The sidecar records which files `test-globs` selected, and the report
/// counts every record, reason and occurrence on its own side.
#[test]
fn unknown_report_counts_library_and_test_files_apart() -> TestResult {
    let project = library_and_test_project()?;
    let sidecar = read_json(&project, "out/smelt-erasure.json")?;
    ensure(
        *at(&sidecar, &["files"])
            == serde_json::json!({
                "src/extra/checks.ts": "test",
                "src/extra/other.ts": "library",
                "src/index.ts": "library",
            }),
        at(&sidecar, &["files"]).to_string(),
    )?;
    let milestone = avoidable_records(&sidecar, false, true);
    ensure(
        avoidable_records(&sidecar, false, false) > milestone
            && milestone > 0
            && avoidable_records(&sidecar, true, false) > 0,
        format!("the fixture erases on both sides, and not only by `any`: {sidecar}"),
    )?;

    let json = smelt_in(
        project.path(),
        &[
            "smelt-unknown-report",
            "out/src",
            "--format",
            "json",
            "--group",
            "extra=src/extra/**",
        ],
    )?;
    let report: serde_json::Value = serde_json::from_str(&json)?;
    let sections = at(&report, &["erasure", "sections"]);
    let row = |files: &str| {
        at(sections, &["rows"])
            .as_array()
            .and_then(|rows| rows.iter().find(|row| at(row, &["files"]) == files))
            .unwrap_or(&serde_json::Value::Null)
    };
    for (files, test) in [("library", false), ("test", true)] {
        let counted = row(files);
        ensure(
            *at(counted, &["avoidable"]) == avoidable_records(&sidecar, test, false)
                && *at(counted, &["avoidable_except_explicit_any"])
                    == avoidable_records(&sidecar, test, true),
            format!("{files}: {counted}"),
        )?;
    }
    for (files, count) in [
        ("library", 2_u64),
        ("library: extra", 1),
        ("library: ungrouped", 1),
        ("test: extra", 1),
        ("test: ungrouped", 0),
    ] {
        ensure(
            *at(row(files), &["source_files"]) == count,
            format!("{files}: {sections}"),
        )?;
    }
    // Library, test and crate root add up to the total the gate judges.
    let parts = [
        number(row("library"), &["avoidable_occurrences"]),
        number(row("test"), &["avoidable_occurrences"]),
        number(sections, &["shared_avoidable_occurrences"]),
    ];
    ensure(
        parts.iter().sum::<u64>() == number(&report, &["category_totals", "avoidable-erasure"])
            && parts.first() > Some(&0),
        json,
    )?;

    // A group that selects nothing is a mistyped glob, not a zero.
    let (ok, _, stderr) = run(
        project.path(),
        &["smelt-unknown-report", "out/src", "--group", "x=lib/**"],
    )?;
    ensure(!ok && stderr.contains("selects no measured file"), stderr)
}

/// A sidecar written before builds recorded the files still reads, and the
/// report says why it does not count library and test files apart.
#[test]
fn unknown_report_reads_a_sidecar_without_files() -> TestResult {
    let project = library_and_test_project()?;
    forget_key(&project, "out/smelt-erasure.json", "files")?;
    let markdown = smelt_in(project.path(), &["smelt-unknown-report", "out/src"])?;
    ensure(
        markdown.contains("does not say which files are tests")
            && markdown.contains("## Avoidable erasure by reason"),
        markdown,
    )
}

/// The typedness report counts the same files apart, from the sidecar and from
/// a manifest lowered in-process alike.
#[test]
fn typedness_report_counts_library_and_test_files_apart() -> TestResult {
    let project = library_and_test_project()?;
    let measure = |input: &str| {
        smelt_in(
            project.path(),
            &["typedness-report", input, "--format", "json"],
        )
    };
    let json = measure("out")?;
    ensure(
        measure("Smelt.toml")? == json,
        "the manifest measures differently",
    )?;
    let report: serde_json::Value = serde_json::from_str(&json)?;
    ensure(
        *at(&report, &["test_files"]) == serde_json::json!([TEST_FILE]),
        json.as_str(),
    )?;
    let erased = |file: &str| number(&report, &["programs", file, "values", "erased"]);
    let (index, other, test) = (
        erased("src/index.ts"),
        erased("src/extra/other.ts"),
        erased(TEST_FILE),
    );
    let library = index.saturating_add(other);
    ensure(index > 0 && other > 0 && test > 0 && library != test, json)?;
    let markdown = smelt_in(
        project.path(),
        &["typedness-report", "out", "--group", "extra=src/extra/**"],
    )?;
    for row in [
        format!("| library | 2 | {library} of "),
        format!("| library: extra | 1 | {other} of "),
        format!("| library: ungrouped | 1 | {index} of "),
        format!("| test | 1 | {test} of "),
    ] {
        ensure(markdown.contains(&row), format!("no `{row}` in {markdown}"))?;
    }
    Ok(())
}

/// A typedness baseline written before builds recorded the files still gates:
/// it passes what it measured and fails a rise of one.
#[test]
fn a_typedness_baseline_without_files_still_gates() -> TestResult {
    let project = library_and_test_project()?;
    fs::copy(
        project.path().join("out/smelt-typedness.json"),
        project.path().join("old.json"),
    )?;
    forget_key(&project, "old.json", "test_files")?;
    let gate = || {
        run(
            project.path(),
            &[
                "typedness-report",
                "out",
                "--baseline",
                "old.json",
                "--fail-on-regression",
            ],
        )
    };
    let (unchanged_passes, _, message) = gate()?;
    ensure(unchanged_passes, message)?;

    let mut lowered = read_json(&project, "old.json")?;
    let erased = lowered
        .pointer_mut("/programs/src~1index.ts/values/erased")
        .ok_or("an erased count")?;
    *erased = erased.as_u64().map(|count| count.saturating_sub(1)).into();
    fs::write(project.path().join("old.json"), lowered.to_string())?;
    let (rise_passes, _, stderr) = gate()?;
    ensure(
        !rise_passes && stderr.contains("src/index.ts: values: erased"),
        format!("a planted rise passed: {stderr}"),
    )
}
