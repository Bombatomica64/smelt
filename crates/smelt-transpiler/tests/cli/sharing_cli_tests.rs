//! CLI tests for `smelt sharing-report` and `smelt copies-report`: which copies
//! stay and why, and the gate on their number (`docs/sharing.md`).

use crate::common;

use std::{fs, path::Path, process::Command};

use common::{TempProject, TestResult, ensure};

/// A program that keeps one list twice, and only looks at the other.
const PROGRAM: &str = "\
interface Pair { first: string[]; second: string[] }
function twice(words: string[]): Pair {
  return { first: words, second: words };
}
function count(others: string[]): number {
  return others.length;
}
const some = ['a', 'b'];
const pair = twice(some);
console.log(pair.first.length, pair.second.length, count(['c']));
";

/// Outcome of one run: success, stdout, stderr.
type RunOutcome = (bool, String, String);

/// Runs smelt in `dir`: whether it succeeded, and what it wrote.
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

/// The project of [`PROGRAM`], built without cargo.
fn project() -> TestResult<TempProject> {
    let project = TempProject::new()?;
    fs::create_dir_all(project.path().join("src"))?;
    fs::write(project.path().join("src/main.ts"), PROGRAM)?;
    fs::write(
        project.path().join("Smelt.toml"),
        "[project]\nname = \"app\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n\
         [output]\ntarget = \"./dist\"\ncrate-name = \"app\"\nbuild = false\n",
    )?;
    let (ok, _, stderr) = run(project.path(), &["build"])?;
    ensure(ok, stderr)?;
    Ok(project)
}

/// A copy that stays is listed with its variable, and with what is in the way.
#[test]
fn a_copy_that_stays_says_why() -> TestResult {
    let project = project()?;
    let (ok, stdout, stderr) = run(project.path(), &["sharing-report", "Smelt.toml"])?;
    ensure(ok, stderr)?;
    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    let listed = report.pointer("/tried/0/kept");
    let kept = listed
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| stdout.clone())?;
    let of = |variable: &str| {
        let named = kept
            .iter()
            .filter(|one| one.get("variable").is_some_and(|name| name == variable));
        named.cloned().collect::<Vec<_>>()
    };
    ensure(
        matches!(&of("words")[..], [one] if one.pointer("/body").is_some_and(|name| name == "twice")
            && one.pointer("/witness/obstacle").is_some_and(|why| why == "UsedAgain")),
        stdout.clone(),
    )?;
    ensure(of("others").is_empty(), stdout)
}

/// The gate takes the program its baseline was recorded for, and refuses it once
/// the baseline has fewer copies.
#[test]
fn more_copies_than_the_baseline_are_refused() -> TestResult {
    let project = project()?;
    let gate = |last: &str| {
        run(
            project.path(),
            &[
                "copies-report",
                "Smelt.toml",
                "dist/src",
                "--baseline",
                "copies.json",
                last,
            ],
        )
    };
    let (recorded, _, first) = gate("--update-baseline")?;
    ensure(recorded, first)?;
    let (taken, _, second) = gate("--fail-on-regression")?;
    ensure(taken, second)?;
    let path = project.path().join("copies.json");
    let mut known: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
    let written = known
        .get_mut("written")
        .ok_or("no number of copies written")?;
    *written = serde_json::json!(0_u8);
    fs::write(&path, known.to_string())?;
    let (accepted, _, stderr) = gate("--fail-on-regression")?;
    ensure(!accepted && stderr.contains("written copies 0 ->"), stderr)
}
