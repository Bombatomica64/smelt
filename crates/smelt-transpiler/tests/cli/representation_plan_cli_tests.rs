//! A build decides the program's representation once.

use crate::common;

use std::{fs, process::Command};

use common::{TempProject, TestResult, ensure_eq};

/// The decisions `smelt build` makes for `source`, in order: the lines
/// `SMELT_GENERIC_TRIAL_TRACE` prints, without their counts.
fn decisions(source: &str) -> TestResult<Vec<String>> {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir.join("src"))?;
    fs::write(dir.join("src/main.ts"), source)?;
    fs::write(
        dir.join("Smelt.toml"),
        "[project]\nname = \"plan\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n\
         [output]\ntarget = \"out\"\nbuild = false\n",
    )?;
    let output = Command::new(env!("CARGO_BIN_EXE_smelt"))
        .current_dir(dir)
        .arg("build")
        .env("SMELT_GENERIC_TRIAL_TRACE", "1")
        .output()?;
    let stderr = String::from_utf8(output.stderr)?;
    common::ensure(output.status.success(), stderr.clone())?;
    Ok(stderr
        .lines()
        .filter_map(|line| line.strip_prefix("generic-trial decision: "))
        .map(|decision| decision.split(',').next().unwrap_or(decision).to_owned())
        .collect())
}

/// The typedness sidecar, the crate and its erasure records come from one
/// decision. An inspected `T` needs the erased runtime, which the first attempt
/// to plan without it finds out before it answers.
#[test]
fn a_build_decides_representation_once() -> TestResult {
    let moved = "function id<T>(value: T): T {\n  return value;\n}\nconsole.log(id(1));\n";
    ensure_eq(&decisions(moved)?, &vec!["final".to_owned()], "a moved `T`")?;
    let erased =
        "function show<T>(value: T): string {\n  return typeof value;\n}\nconsole.log(show(1));\n";
    ensure_eq(
        &decisions(erased)?,
        &vec!["abandoned".to_owned(), "final".to_owned()],
        "an inspected `T`",
    )?;
    let carried = "function id<T>(value: T): T {\n  return value;\n}\n\
                   const held: unknown = id(1);\nconsole.log(typeof held);\n";
    ensure_eq(
        &decisions(carried)?,
        &vec!["final".to_owned()],
        "a carried value",
    )
}

/// Settling an argument list asks its own question about each program it
/// rewrites; the crate is still planned once, after the last rewrite.
#[test]
fn settling_an_argument_list_decides_provisionally() -> TestResult {
    let made = decisions(
        "function keep<A extends unknown[], R>(run: (...args: A) => R): (...args: A) => R {\n\
         \x20 return (...args: A): R => run(...args);\n}\n\
         console.log(keep((n: number): number => n + 1)(1));\n",
    )?;
    let finals = made.iter().filter(|kind| *kind == "final").count();
    ensure_eq(&finals, &1, format!("{made:?}"))?;
    ensure_eq(
        &made.first().map(String::as_str),
        &Some("provisional"),
        format!("{made:?}"),
    )?;
    ensure_eq(
        &made.last().map(String::as_str),
        &Some("final"),
        format!("{made:?}"),
    )
}
