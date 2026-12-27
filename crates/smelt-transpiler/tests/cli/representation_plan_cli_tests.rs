//! A build decides the program's representation once.

use crate::common;

use std::{fs, process::Command};

use common::{TempProject, TestResult, ensure_eq};

/// The decisions `smelt build` makes for `source`, in order: the lines
/// `SMELT_GENERIC_DECISION_TRACE` prints, without their counts.
fn decisions(source: &str) -> TestResult<Vec<String>> {
    built(source).map(|build| build.decisions)
}

/// What `smelt build` says and writes for a program.
struct Built {
    /// Its decisions; see [`decisions`].
    decisions: Vec<String>,
    /// The Rust of the crate.
    written: String,
}

/// Build `source`.
fn built(source: &str) -> TestResult<Built> {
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
        .env("SMELT_GENERIC_DECISION_TRACE", "1")
        .output()?;
    let stderr = String::from_utf8(output.stderr)?;
    common::ensure(output.status.success(), stderr.clone())?;
    let decisions = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("generic decision: "))
        .map(|decision| decision.split(',').next().unwrap_or(decision).to_owned())
        .collect();
    let mut written = String::new();
    for file in fs::read_dir(dir.join("out/src"))? {
        written.push_str(&fs::read_to_string(file?.path())?);
    }
    Ok(Built { decisions, written })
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
    let written = built(source)?.written;
    let names = ["keep", "last", "text", "later"];
    let decided = signatures(&written, &names);
    ensure_eq(&decided.len(), &names.len(), format!("{decided:?}"))?;
    ensure_eq(&signatures(&direct, &names), &decided, "the signatures")
}

/// The typedness sidecar, the crate and its erasure records come from one
/// decision, also when the program needs the erased runtime, as a list of `T`
/// written as text does.
#[test]
fn a_build_decides_representation_once() -> TestResult {
    let moved = "function id<T>(value: T): T {\n  return value;\n}\nconsole.log(id(1));\n";
    ensure_eq(&decisions(moved)?, &vec!["final".to_owned()], "a moved `T`")?;
    let erased = "function text<T>(items: T[]): string {\n  return items.join();\n}\nconsole.log(text([1, 2]));\n";
    ensure_eq(
        &decisions(erased)?,
        &vec!["final".to_owned()],
        "a list of `T` as text",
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

/// The plan decides every static call the emitter renders.
///
/// One body is rendered in several places, each with an answer of its own, so
/// the calls of a base initializer, an inherited method, a `super` copy, a
/// closure inside an inherited method and the shared accessor of a function
/// stored on a generic class call a function no other body calls: a decision
/// made for another body cannot stand in for theirs. A call without a decision
/// trips the assertion in `call_decision::planned_call`. Planted defects
/// (2026-12-22, restored after): leaving out any one of the five kinds of body
/// fails this test.
#[test]
fn the_plan_decides_the_calls_of_every_emitted_body() -> TestResult {
    let made = decisions(
        "function first<T>(a: T, _b: T): T { return a; }\n\
         function second<T>(a: T, _b: T): T { return a; }\n\
         function third<T>(a: T, _b: T): T { return a; }\n\
         function fourth<T>(a: T, _b: T): T { return a; }\n\
         class Base<T> {\n\
         \x20 value: T;\n\
         \x20 constructor(value: T) { this.value = first(value, value); }\n\
         \x20 kept(): T { return second(this.value, this.value); }\n\
         \x20 replaced(): T { return third(this.value, this.value); }\n\
         \x20 each(xs: T[]): T[] { return xs.map((x) => fourth(x, this.value)); }\n\
         }\n\
         class Derived extends Base<number> {\n\
         \x20 constructor() { super(1); }\n\
         \x20 override replaced(): number { return super.replaced() + 1; }\n\
         }\n\
         type Found<T> = [[T, number][], string[]] | [[T, string][]];\n\
         function fifth<T>(this: Holder<T>, key: string): Found<T> { return [[[this.value, key]]]; }\n\
         class Holder<T> {\n\
         \x20 value: T;\n\
         \x20 constructor(value: T) { this.value = value; }\n\
         \x20 find: typeof fifth<T> = fifth;\n\
         }\n\
         console.log(new Holder<string>(\"x\").find(\"k\").length);\n\
         const made = new Derived();\n\
         console.log(made.kept(), made.replaced(), made.each([1, 2]).length);\n",
    )?;
    ensure_eq(
        &made.last().map(String::as_str),
        &Some("final"),
        format!("{made:?}"),
    )
}
