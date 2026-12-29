//! When `print` writes its text, and what a failed write does.

use std::fs;
use std::io::{Read, pipe};
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::common::{
    TempProject, TestResult, edit_generated_main, ensure, ensure_eq, hold_print_flusher_back,
    output_within, program_run_limit, python_runs_corpus, with_generated_binary,
};
use crate::{build_python_fixture, python_fixtures, python_golden, verify_python_parity};

/// Build fixture `name` and hand its binary to `check`.
pub(super) fn with_fixture_binary(
    name: &str,
    check: impl FnOnce(&Path) -> TestResult,
) -> TestResult {
    let project = TempProject::new()?;
    build_python_fixture(name, project.path())?;
    with_generated_binary(&project.path().join("dist/Cargo.toml"), check)
}

/// [`with_fixture_binary`] with the flusher thread held back and `edit` made to
/// the generated crate: only the program's own flushes write.
fn with_held_binary(
    name: &str,
    edit: impl FnOnce(&Path) -> TestResult,
    check: impl FnOnce(&Path) -> TestResult,
) -> TestResult {
    let project = TempProject::new()?;
    build_python_fixture(name, project.path())?;
    let dist = project.path().join("dist");
    hold_print_flusher_back(&dist)?;
    edit(&dist)?;
    with_generated_binary(&dist.join("Cargo.toml"), check)
}

/// Bursts of `print` around a computation, the last one up to the end of the
/// program: nothing is lost or moved.
#[test]
fn a_burst_is_printed_whole() -> TestResult {
    verify_python_parity("print_burst")
}

/// The end of each burst is written while the program computes, not with the
/// next line. `CPython` holds it, so only the generated program is run.
#[test]
fn a_burst_does_not_wait_for_the_next_print() -> TestResult {
    with_fixture_binary("print_burst", |binary| {
        let mut program = Command::new(binary).stdout(Stdio::piped()).spawn()?;
        let mut stdout = program.stdout.take().ok_or("no stdout")?;
        let mut seen = String::new();
        let mut chunk = [0; 4096];
        for part in 0..2 {
            let last = format!("part {part} line 199\n");
            while !seen.contains(&last) {
                let read = stdout.read(&mut chunk)?;
                ensure(read > 0, "the program ended before its last burst")?;
                seen.push_str(std::str::from_utf8(chunk.get(..read).unwrap_or_default())?);
            }
            ensure(
                seen.matches("computed").count() == part,
                format!("burst {part} came with the line after the computation"),
            )?;
        }
        std::io::copy(&mut stdout, &mut std::io::sink())?;
        ensure(program.wait()?.success(), "the program failed")
    })
}

/// Runs `binary` with both output streams on one pipe.
fn merged_streams(binary: &Path) -> TestResult<String> {
    let mut merged = Command::new("sh");
    merged.args(["-c", "exec \"$0\" 2>&1"]).arg(binary);
    let output = output_within(&mut merged, program_run_limit(), "the generated program")?;
    Ok(String::from_utf8(output.stdout)?)
}

/// Standard output and standard error on one pipe keep the program's order,
/// text without a newline and an uncaught exception included. (`CPython`
/// writes all of standard error first there.)
#[test]
fn both_streams_keep_the_order_of_the_program() -> TestResult {
    let mut expected = (0_u32..300)
        .map(|line| {
            if line % 50 == 49 {
                format!("out {line}\nerr {line}\n")
            } else {
                format!("out {line}\n")
            }
        })
        .collect::<String>();
    expected.push_str("no newline");
    with_held_binary(
        "print_streams",
        |_| Ok(()),
        |binary| {
            let merged = merged_streams(binary)?;
            let report = merged
                .strip_prefix(&expected)
                .ok_or_else(|| format!("the streams are out of order:\n{merged}"))?;
            ensure(
                report.contains("boom"),
                format!("no report of the exception: {report}"),
            )
        },
    )
}

/// The same for an exception that ends the program from inside `print`: one a
/// `__str__` raises, which `main` returns, and one a `__repr__` raises while a
/// list is written, which the panic hook reports.
#[test]
fn an_exception_in_print_is_reported_after_the_printed_lines() -> TestResult {
    for name in ["print_raising_text", "print_raising_repr"] {
        let printed = python_golden(name)?;
        with_held_binary(
            name,
            |_| Ok(()),
            |binary| {
                let merged = merged_streams(binary)?;
                let report = merged
                    .strip_prefix(&printed)
                    .ok_or_else(|| format!("{name}: the report is out of order:\n{merged}"))?;
                ensure(
                    report.contains("no text"),
                    format!("{name}: no report of the exception: {report}"),
                )
            },
        )?;
    }
    Ok(())
}

/// The same for a Rust panic, put in place of the end of the program.
#[test]
fn a_panic_is_reported_after_the_printed_lines() -> TestResult {
    let printed = python_golden("print_burst")?;
    with_held_binary(
        "print_burst",
        |dist| {
            edit_generated_main(
                dist,
                "\nsmelt_end_print();\n",
                "\npanic!(\"stopped here\");\n",
            )
        },
        |binary| {
            let merged = merged_streams(binary)?;
            let report = merged
                .strip_prefix(&printed)
                .ok_or_else(|| format!("the report is out of order:\n{merged}"))?;
            ensure(
                report.contains("stopped here"),
                format!("no report of the panic: {report}"),
            )
        },
    )
}

/// Runs `program` with standard output on a pipe nobody reads.
fn with_no_reader(program: &mut Command) -> TestResult<Output> {
    let (reader, writer) = pipe()?;
    drop(reader);
    Ok(program
        .stdin(Stdio::null())
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()?)
}

/// Behaviour, against `CPython`: when nobody reads standard output, a `print`
/// that need not write yet does not fail, one that must raises an `OSError` a
/// program can catch, and the program ends with exit code 120.
#[test]
fn a_print_nobody_reads_raises_when_it_must_write() -> TestResult {
    for (name, before) in [
        (
            "print_closed",
            "the first print did not fail\ncaught [Errno 32] Broken pipe\nafter\n",
        ),
        ("print_closed_flush", ""),
        (
            "print_closed_keywords",
            "end: BrokenPipeError [Errno 32] Broken pipe\nflush: BrokenPipeError [Errno 32] Broken pipe\n",
        ),
    ] {
        if python_runs_corpus() {
            let script = python_fixtures()?.join(format!("{name}.py"));
            let output = with_no_reader(Command::new("python3").arg("-I").arg(script))?;
            let report = String::from_utf8(output.stderr)?;
            ensure_eq(
                &output.status.code(),
                &Some(120_i32),
                format!("python3 on {name}"),
            )?;
            ensure(
                report.contains(before)
                    && report.ends_with("BrokenPipeError: [Errno 32] Broken pipe\n")
                    && !report.contains("\nnot reached\n"),
                format!("python3 on {name}: {report}"),
            )?;
        }
        with_fixture_binary(name, |binary| {
            let output = with_no_reader(&mut Command::new(binary))?;
            ensure_eq(
                &output.status.code(),
                &Some(120_i32),
                format!("{name}'s exit code"),
            )?;
            ensure_eq(
                &String::from_utf8(output.stderr)?,
                &format!("{before}BrokenPipeError: [Errno 32] Broken pipe\n"),
                format!("{name}'s standard error"),
            )
        })?;
    }
    Ok(())
}

/// On a terminal the program prints the same text. `script` runs it on one.
#[test]
fn a_terminal_shows_the_same_text() -> TestResult {
    with_fixture_binary("print_burst", |binary| {
        let mut terminal = Command::new("script");
        terminal
            .args(["-q", "-e", "-c"])
            .arg(binary)
            .arg("/dev/null");
        let output = output_within(
            &mut terminal,
            program_run_limit(),
            "the program in `script`",
        )?;
        ensure_eq(
            &String::from_utf8(output.stdout)?.replace("\r\n", "\n"),
            &fs::read_to_string(python_fixtures()?.join("print_burst.stdout"))?,
            "the text on a terminal",
        )
    })
}
