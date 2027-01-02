//! Python's `os`, `sys`, `subprocess` and `argparse`.

use std::os::unix::process::CommandExt as _;
use std::process::Command;

use crate::common::{TestResult, ensure, every_failure};

use crate::verified_program;

use super::printed_text::with_fixture_binary;

/// Behaviour, against `CPython`: how `os.path` takes a path apart and joins it.
#[test]
fn library_os_paths() -> TestResult {
    verified_program("library_os_paths").map(drop)
}

/// Behaviour, against `CPython`: folders, the environment, the standard streams
/// as values, and `sys.exit`.
#[test]
fn library_os_and_sys() -> TestResult {
    verified_program("library_os_and_sys").map(drop)
}

/// Behaviour, against `CPython`: a program that ends by `sys.exit` or by an
/// exception has the status and the last line on standard error that `CPython`
/// 3.14 gives it, after its `finally` blocks ran and its output was written.
#[test]
fn library_exit_status() -> TestResult {
    verified_program("library_exit_status").map(drop)?;
    let ends = [
        ("nothing", 0_i32, "leaves with None", ""),
        ("number", 7_i32, "leaves with 7", ""),
        ("wide", 44_i32, "leaves with 300", ""),
        ("negative", 255_i32, "leaves with -1", ""),
        ("truth", 1_i32, "leaves with True", ""),
        ("text", 1_i32, "leaves with it stopped", "it stopped"),
        ("raised", 3_i32, "leaves with 3", ""),
        // `CPython` writes a traceback, and this line without `Error: `.
        ("failed", 1_i32, "start 1", "Error: ValueError: no such way"),
        ("other", 1_i32, "start 1", ""),
    ];
    with_fixture_binary("library_exit_status", |binary| {
        for (how, status, line, error) in ends {
            let output = Command::new(binary).arg(how).output()?;
            ensure(
                output.status.code() == Some(status),
                format!("{how}: ended with {:?}", output.status),
            )?;
            let printed = String::from_utf8(output.stdout)?;
            ensure(
                printed.contains(line) && printed.ends_with("cleaned up\n"),
                format!("{how}: printed {printed}"),
            )?;
            let told = String::from_utf8(output.stderr)?;
            ensure(
                told.lines().last().unwrap_or_default() == error,
                format!("{how}: told {told}"),
            )?;
        }
        Ok(())
    })
}

/// Behaviour, against `CPython`: an exit raised by a function the program holds
/// in a list or a dictionary has its status too, after the output before it.
#[test]
fn library_exit_from_held_functions() -> TestResult {
    verified_program("library_exit_from_held_functions").map(drop)?;
    let ends = [
        ("number", 7_i32, "goes on\nnumber\n", ""),
        ("nothing", 0_i32, "goes on\nnothing\n", ""),
        ("text", 1_i32, "goes on\ntext\n", "it stopped"),
        // `CPython` writes a traceback, and this line without `Error: `.
        (
            "failed",
            1_i32,
            "goes on\nfailed\n",
            "Error: ValueError: no such way",
        ),
        ("goes_on", 0_i32, "goes on\ngoes on\nthe end\n", ""),
        ("cleaned", 7_i32, "goes on\nnumber\ncleaned up\n", ""),
    ];
    with_fixture_binary("library_exit_from_held_functions", |binary| {
        for (how, status, printed, error) in ends {
            let output = Command::new(binary).arg(how).output()?;
            let told = String::from_utf8(output.stderr)?;
            ensure(
                output.status.code() == Some(status)
                    && String::from_utf8(output.stdout)? == printed
                    && told.lines().last().unwrap_or_default() == error,
                format!("{how}: ended with {:?}, told {told}", output.status),
            )?;
        }
        Ok(())
    })
}

/// Behaviour, against `CPython`: programs run by `subprocess` with their text or
/// bytes, their streams, folder and environment, and each way they fail.
#[test]
fn library_subprocess() -> TestResult {
    verified_program("library_subprocess").map(drop)
}

/// Behaviour, against `CPython`: the command lines that `argparse` reads into
/// typed options, its actions, commands and help, and the status and the text of
/// one that is refused. The words stay text: no option of the command line is
/// read as a value of no static type.
#[test]
fn library_argparse() -> TestResult {
    let source = verified_program("library_argparse")?;
    ensure(
        !source.contains("into_py_value((smelt_py_list_read("),
        "a word is read as a value of no static type",
    )?;
    with_fixture_binary("library_argparse", |binary| {
        let output = Command::new(binary)
            .args(["a", "--mode", "other"])
            .env("COLUMNS", "80")
            .output()?;
        ensure(
            output.status.code() == Some(2_i32),
            format!("ended with {:?}", output.status),
        )?;
        ensure(output.stdout.is_empty(), "an error went to standard output")?;
        let told = String::from_utf8(output.stderr)?;
        let expected = "\
usage: tool [-h] [--count COUNT] [--ratio RATIO] [--out FILE]
            [--mode {fast,slow}] [-v] [--no-color]
            source [names ...]
tool: error: argument --mode: invalid choice: 'other' (choose from 'fast', 'slow')
";
        ensure(told == expected, format!("told {told}"))
    })
}

/// Behaviour, against `CPython`: files and trees copied, moved and removed by
/// `shutil`, in the folders that `tempfile` makes and removes.
#[test]
fn library_shutil() -> TestResult {
    verified_program("library_shutil").map(drop)
}

/// A path of `shutil` that is a literal, in a program that needs nothing else of it.
#[test]
fn library_shutil_literal_paths() -> TestResult {
    verified_program("library_shutil_literal_paths").map(drop)
}

/// Behaviour, against `CPython`: a change of `os.environ` reaches `shutil.which`, the
/// folder of `tempfile`, the width of a help text and a program that is run.
#[test]
fn library_reads_environ() -> TestResult {
    verified_program("library_reads_environ").map(drop)
}

/// Behaviour, against `CPython`: the help, the output, the errors and the exit status
/// of twelve programs over many command lines, among them a shortened option, one
/// given twice, a negative number and words after an option.
///
/// `library_command_lines.json` holds what `CPython` 3.14 answers to each line, 80
/// columns wide and without colours.
#[test]
fn library_command_lines() -> TestResult {
    verified_program("library_command_lines").map(drop)?;
    let recorded = include_str!("../fixtures/python-parity/library_command_lines.json");
    let lines: Vec<CommandLine> = serde_json::from_str(recorded)?;
    with_fixture_binary("library_command_lines", |binary| {
        every_failure(lines.iter().map(|line| {
            let output = Command::new(binary)
                .arg0("library_command_lines.py")
                .args(&line.args)
                .env("COLUMNS", "80")
                .env("NO_COLOR", "1")
                .output()?;
            let answered = (
                output.status.code(),
                String::from_utf8(output.stdout)?,
                String::from_utf8(output.stderr)?,
            );
            let expected = (Some(line.status), line.stdout.clone(), line.stderr.clone());
            ensure(
                answered == expected,
                format!("{:?}: {answered:?}, not {expected:?}", line.args),
            )
        }))
    })
}

/// A command line and what `CPython` answers to it.
#[derive(serde::Deserialize)]
struct CommandLine {
    /// The words after the program's name.
    args: Vec<String>,
    /// The exit status.
    status: i32,
    /// The standard output.
    stdout: String,
    /// The standard error.
    stderr: String,
}

/// The answers of `shutil.copy`, `copy2` and `move`: the path they were given, or
/// the text of the place inside a folder, each of its own type. They were untyped,
/// so a program could not use one as a `str`.
#[test]
fn library_shutil_places() -> TestResult {
    verified_program("library_shutil_places").map(drop)
}
