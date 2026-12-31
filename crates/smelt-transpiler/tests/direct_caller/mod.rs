//! `smelt build` against a caller of the compiler's libraries.
//!
//! It links the compiler, which the tests under `cli/` must not:
//! `smelt-parity-tests` runs those against a `smelt` that is already built.

use crate::common;

use std::{fs, process::Command};

use common::{TempProject, TestResult, ensure_eq};

/// The Rust `smelt build` writes for the program `source`.
fn built(source: &str) -> TestResult<String> {
    let project = TempProject::new()?;
    let dir = project.path();
    fs::create_dir_all(dir.join("src"))?;
    fs::write(dir.join("src/main.ts"), source)?;
    fs::write(
        dir.join("Smelt.toml"),
        "[project]\nname = \"plan\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n\
         [output]\ntarget = \"out\"\nbuild = false\n",
    )?;
    let output = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(dir)
        .arg("build")
        .output()?;
    common::ensure(
        output.status.success(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )?;
    let mut written = String::new();
    for file in fs::read_dir(dir.join("out/src"))? {
        written.push_str(&fs::read_to_string(file?.path())?);
    }
    Ok(written)
}

/// The signature of each function of `names` in the Rust text `written`, sorted.
fn signatures<'text>(written: &'text str, names: &[&str]) -> Vec<&'text str> {
    let mut found: Vec<_> = written
        .lines()
        .filter_map(|line| line.split_once("fn ").map(|(_, signature)| signature))
        .filter(|signature| {
            names.iter().any(|name| {
                signature
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with(['<', '(']))
            })
        })
        .collect();
    found.sort_unstable();
    found
}

/// A manifest build and a caller that hands its MIR to codegen unsettled decide
/// the same: an argument list, two parameters named `T` and a capture.
#[test]
fn a_build_decides_as_a_direct_caller_does() -> TestResult {
    let source = "function keep<A extends unknown[], R>(run: (...args: A) => R): (...args: A) => R {\n\
                  \x20 return (...args: A): R => run(...args);\n}\n\
                  function last<T>(values: T[], index: number): T {\n\
                  \x20 return index + 1 === values.length ? values[index]! : last(values, index + 1);\n}\n\
                  function text<T>(items: T[]): string {\n  return items.join();\n}\n\
                  function later<T>(value: T): () => T {\n  return (): T => value;\n}\n\
                  console.log(keep((n: number): number => n + 1)(last([1, 2], 0)) + later(3)(), text([1]));\n";
    let mut lowering = smelt_frontend_ts::HirCtx::new();
    smelt_frontend_ts::to_hir(source, smelt_hir::FileId(0), &mut lowering)
        .map_err(|error| format!("{error:?}"))?;
    let mut mir = smelt_mir::lower_hir(&lowering.krate).map_err(|error| format!("{error:?}"))?;
    smelt_mir::opt::optimize(&mut mir);
    let direct = smelt_codegen_rust::emit_source(&mir).map_err(|error| format!("{error:?}"))?;
    let written = built(source)?;
    let names = ["keep", "last", "text", "later"];
    let decided = signatures(&written, &names);
    ensure_eq(&decided.len(), &names.len(), format!("{decided:?}"))?;
    ensure_eq(&signatures(&direct, &names), &decided, "the signatures")
}
