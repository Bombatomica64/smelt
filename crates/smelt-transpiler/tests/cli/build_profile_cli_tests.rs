//! How the generated crate is built: its allocator, AVX2, and `smelt tune`.

use crate::common;

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use common::{
    TempProject, TestResult, build_generated_artifacts, ensure, ensure_eq, ensure_node_agrees,
    nested_cargo, output_within, program_run_limit, smelt_in,
};
use smelt_specialize::prereq::missing_prerequisite;

/// Writes a project whose one source is `source`, with `settings` after the
/// `[output]` keys.
fn write_project(root: &Path, source: &str, settings: &str) -> TestResult {
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/main.ts"), source)?;
    fs::write(
        root.join("Smelt.toml"),
        format!(
            "[project]\nname = \"profiled\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n\
             [output]\ntarget = \"./dist\"\n{settings}"
        ),
    )
    .map_err(Into::into)
}

/// [`write_project`], then `smelt build`.
fn project(root: &Path, source: &str, settings: &str) -> TestResult {
    write_project(root, source, settings)?;
    smelt_in(root, &["build"]).map(drop)
}

/// A program gets mimalloc and the AVX2 flags with the check that goes with
/// them; each has its way back, which also undoes an earlier build; a library
/// leaves both choices to the program that uses it.
#[test]
fn allocator_and_avx2_are_on_for_programs_and_can_be_turned_off() -> TestResult {
    let temp = TempProject::new()?;
    let source =
        "export function twice(x: number): number { return x * 2; }\nconsole.log(twice(2));\n";
    for (settings, on) in [
        ("", true),
        ("\n[rust]\nallocator = \"system\"\navx2 = false\n", false),
        ("", true),
        ("kind = \"library\"\n", false),
    ] {
        project(temp.path(), source, settings)?;
        let dist = temp.path().join("dist");
        let root = dist.join(if settings.contains("library") {
            "src/lib.rs"
        } else {
            "src/main.rs"
        });
        let (manifest, text) = (
            fs::read_to_string(dist.join("Cargo.toml"))?,
            fs::read_to_string(root)?,
        );
        for (what, found) in [
            ("the mimalloc crate", manifest.contains("\nmimalloc = ")),
            ("the allocator", text.contains("#[global_allocator]")),
            ("the check's module", text.contains("mod smelt_avx2_check;")),
            ("the check", dist.join("src/smelt_avx2_check.rs").exists()),
            ("the flags", dist.join(".cargo/config.toml").exists()),
        ] {
            ensure_eq(&found, &on, format!("{what} with {settings:?}"))?;
        }
    }
    Ok(())
}

/// A build without a C compiler says how to do without one, and with that
/// setting the same program builds.
#[test]
fn a_build_without_a_c_compiler_names_the_way_back() -> TestResult {
    let smelt = common::smelt_bin::smelt_bin()?;
    for (settings, builds) in [("", false), ("\n[rust]\nallocator = \"system\"\n", true)] {
        let temp = TempProject::new()?;
        write_project(
            temp.path(),
            "console.log(\"on\");\n",
            &format!("build = true\n{settings}"),
        )?;
        let output = Command::new(smelt)
            .current_dir(temp.path())
            .arg("build")
            .env("CC", temp.path().join("no-c-compiler"))
            .env_remove("CARGO_TARGET_DIR")
            .output()?;
        let errors = String::from_utf8_lossy(&output.stderr);
        ensure_eq(&output.status.success(), &builds, errors.clone())?;
        ensure_eq(
            &errors.contains("mimalloc, the program's allocator"),
            &!builds,
            errors.clone(),
        )?;
    }
    Ok(())
}

/// Float results that one rounding less, or another order of additions, would
/// change: a fused `a * b + c` prints 5.551115123125783e-17 first.
const FLOATS: &str = "\
function fused(a: number, b: number, c: number): number { return a * b + c; }
function dot(a: number[], b: number[]): number {
  let sum = 0;
  for (let i = 0; i < a.length; i++) sum += a[i] * b[i];
  return sum;
}
const xs: number[] = [];
const ys: number[] = [];
for (let i = 1; i <= 2000; i++) {
  xs.push(1 / i);
  ys.push(Math.sqrt(i) * (i % 2 === 0 ? 0.1 : -0.3));
}
console.log(fused(0.1, 10, -1), fused(1 / 3, 3, -1), fused(1.1, 1.1, -1.21));
console.log(dot(xs, ys), dot(ys, ys), dot(xs, xs));
console.log(xs.map((x, i) => x * ys[i] - 0.7 * x + ys[i] / 3).reduce((a, b) => a + b, 0));
let state = 0.5;
for (let i = 0; i < 1000; i++) state = 3.9 * state * (1 - state) + 1e-9 * i;
console.log(state);
";

/// The programs of the parity tests are built with AVX2, as plain `cargo build`
/// in the generated folder builds them, and every float prints as Node prints
/// it, as it does without AVX2.
#[test]
fn avx2_changes_no_float_result() -> TestResult {
    let mut printed = Vec::new();
    for settings in ["", "\n[rust]\navx2 = false\n"] {
        let temp = TempProject::new()?;
        project(temp.path(), FLOATS, settings)?;
        let dist = temp.path().join("dist");
        let build = build_generated_artifacts(
            nested_cargo().args(["build", "--release"]),
            &dist.join("Cargo.toml"),
        )?;
        let binary = build.executables().last().ok_or("no program was built")?;
        // The check is compiled only into a program that uses AVX2.
        let checked = fs::read(binary)?
            .windows(b"needs a processor with AVX2".len())
            .any(|bytes| bytes == b"needs a processor with AVX2");
        ensure_eq(
            &checked,
            &(settings.is_empty() && cfg!(all(unix, target_arch = "x86_64"))),
            format!("AVX2 with {settings:?}"),
        )?;
        let output = output_within(
            &mut Command::new(binary),
            program_run_limit(),
            "the generated program",
        )?;
        ensure(
            output.status.success(),
            String::from_utf8_lossy(&output.stderr),
        )?;
        printed.push(String::from_utf8(output.stdout)?);
    }
    let [with, without] = printed.as_slice() else {
        return Err("two programs were to run".into());
    };
    ensure_eq(with, without, "the output with and without AVX2")?;
    ensure_node_agrees(
        &[("main.ts", FLOATS)],
        "main.ts",
        with,
        "avx2_changes_no_float_result",
    )
}

/// A program that prints how long its arguments are, in the crate `profiled`.
fn counting_project(root: &Path) -> TestResult {
    write_project(
        root,
        "let n = 0;\nfor (const text of process.argv.slice(2)) n += text.length;\nconsole.log(n);\n",
        "crate-name = \"profiled\"\n",
    )
}

/// What `smelt tune` with `arguments` does for the project in `root`.
fn tune(root: &Path, arguments: &[&str]) -> TestResult<Output> {
    Ok(Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(root)
        .arg("tune")
        .args(arguments)
        .env_remove("CARGO_TARGET_DIR")
        .output()?)
}

/// The program that `smelt tune` says in `messages` it built runs.
fn tuned_program_runs(messages: &str) -> TestResult {
    let program = messages
        .lines()
        .find_map(|line| line.strip_prefix("Built "))
        .ok_or("the program is named")?;
    let output = Command::new(program).args(["ab", "c"]).output()?;
    ensure_eq(
        &String::from_utf8(output.stdout)?,
        &"3\n".to_owned(),
        "the tuned program",
    )
}

/// `smelt tune` records a run of the program, keeps the recording beside
/// `Smelt.toml`, and builds from it again without a run.
#[test]
fn tune_records_a_run_and_builds_from_the_recording() -> TestResult {
    let temp = TempProject::new()?;
    let root = temp.path();
    counting_project(root)?;
    let missing = tune(root, &["--recorded"])?;
    ensure(!missing.status.success(), "there is no recording yet")?;
    ensure(
        String::from_utf8_lossy(&missing.stderr).contains("profiled.profdata"),
        String::from_utf8_lossy(&missing.stderr),
    )?;

    let recorded = tune(root, &["--", "one", "three"])?;
    let messages = String::from_utf8_lossy(&recorded.stderr).into_owned();
    if messages.contains("rustup component add llvm-tools") {
        return missing_prerequisite(
            "tune_records_a_run_and_builds_from_the_recording",
            "llvm-profdata",
        );
    }
    ensure(recorded.status.success(), messages.as_str())?;
    ensure(!messages.contains("cannot read"), messages.as_str())?;
    ensure_eq(
        &String::from_utf8(recorded.stdout)?,
        &"8\n".to_owned(),
        "the recorded run prints to the terminal",
    )?;
    ensure(
        root.join("profiled.profdata").is_file(),
        "the recording is kept",
    )?;
    tuned_program_runs(&messages)?;

    let again = tune(root, &["--recorded"])?;
    let messages_again = String::from_utf8_lossy(&again.stderr);
    ensure(again.status.success(), messages_again.as_ref())?;
    ensure(
        !messages_again.contains("cannot read"),
        messages_again.as_ref(),
    )?;
    tuned_program_runs(&messages_again)
}

/// A recording the compiler cannot read is left out with a warning, also by a
/// compiler that ends a build on such a file (Rust 1.101).
#[test]
fn an_unreadable_recording_is_left_out() -> TestResult {
    let temp = TempProject::new()?;
    let root = temp.path();
    counting_project(root)?;
    fs::write(root.join("profiled.profdata"), "of another compiler")?;
    let built = tune(root, &["--recorded"])?;
    let messages = String::from_utf8_lossy(&built.stderr);
    ensure(built.status.success(), messages.as_ref())?;
    ensure(
        messages.contains("warning: the compiler cannot read the recording"),
        messages.as_ref(),
    )?;
    tuned_program_runs(&messages)
}
