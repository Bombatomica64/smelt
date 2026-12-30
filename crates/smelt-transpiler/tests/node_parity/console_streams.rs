//! What goes to standard output and what to standard error.

use std::fs;
use std::io::pipe;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::build_fixture;
use crate::common::{
    TestResult, ensure, ensure_eq, node_runs_typescript, node_typescript_streams_in_zone,
    output_within, program_run_limit, with_generated_binary, workspace_root,
};

/// Check both streams of fixture `name` against `<name>.stdout` and
/// `<name>.stderr`, for Node and for the generated program.
fn verify_streams(name: &str) -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = (
        fs::read_to_string(fixtures.join(format!("{name}.stdout")))?,
        fs::read_to_string(fixtures.join(format!("{name}.stderr")))?,
    );
    let (files, project) = build_fixture(name, &[])?;
    if node_runs_typescript() {
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(file, text)| (file.as_str(), text.as_str()))
            .collect();
        let node = node_typescript_streams_in_zone(
            &borrowed,
            "main.ts",
            smelt_stdlib::NODE_PROFILE_TIMEZONE,
        )?;
        ensure_eq(&node, &expected, format!("Node's streams for {name}"))?;
    }
    with_generated_binary(project.path(), |binary| {
        let output = output_within(
            &mut Command::new(binary),
            program_run_limit(),
            "the generated program",
        )?;
        ensure(output.status.success(), format!("{name} failed"))?;
        ensure_eq(
            &(
                String::from_utf8(output.stdout)?,
                String::from_utf8(output.stderr)?,
            ),
            &expected,
            format!("the streams of {name}"),
        )
    })
}

/// Behaviour, against Node: `console.error` and `warn` go to standard error,
/// `log`, `info` and `debug` to standard output, and `process.stdout.write`
/// writes its text as it is, with no newline, and answers `true`.
#[test]
fn each_console_method_writes_to_its_stream() -> TestResult {
    verify_streams("console_streams")
}

/// Behaviour, against Node: text written with no newline is out before the
/// next write to the other stream. `console_streams.merged` was recorded from
/// Node with both streams on one pipe.
#[test]
fn text_without_a_newline_is_written_at_once() -> TestResult {
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join("console_streams.merged"))?;
    let (_, project) = build_fixture("console_streams", &[])?;
    with_generated_binary(project.path(), |binary| {
        let mut merged = Command::new("sh");
        merged.args(["-c", "exec \"$0\" 2>&1"]).arg(binary);
        let output = output_within(&mut merged, program_run_limit(), "the generated program")?;
        ensure_eq(
            &String::from_utf8(output.stdout)?,
            &expected,
            "the order of both streams",
        )
    })
}

/// The exit code of `program` run with `PLAN` set to `plan` and both output
/// streams on a pipe nobody reads.
fn exit_code_with_no_reader(program: &mut Command, plan: &str) -> TestResult<Option<i32>> {
    let (reader, writer) = pipe()?;
    drop(reader);
    let status = program
        .env("PLAN", plan)
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .status()?;
    Ok(status.code())
}

/// Check that fixture `name` ends with the exit code of each `(plan, code)`
/// when nobody reads its output, in Node and in the generated program.
fn verify_exit_codes(name: &str, plans: &[(&str, i32)]) -> TestResult {
    let source = workspace_root()?.join(format!(
        "crates/smelt-transpiler/tests/fixtures/node-parity/{name}.ts"
    ));
    if node_runs_typescript() {
        for (plan, code) in plans {
            let mut node = Command::new("node");
            node.args(["--experimental-transform-types", "--no-warnings"])
                .arg(&source);
            ensure_eq(
                &exit_code_with_no_reader(&mut node, plan)?,
                &Some(*code),
                format!("Node on {name} with PLAN={plan}"),
            )?;
        }
    }
    let (_, project) = build_fixture(name, &[])?;
    with_generated_binary(project.path(), |binary: &Path| {
        for (plan, code) in plans {
            ensure_eq(
                &exit_code_with_no_reader(&mut Command::new(binary), plan)?,
                &Some(*code),
                format!("{name} with PLAN={plan}"),
            )?;
        }
        Ok(())
    })
}

/// Behaviour, against Node: when nobody reads a stream, `console` carries on
/// through the first turn of the event loop in which the stream fails, and a
/// failed write in a later turn, or one by `write` alone, stops the program
/// with exit code 1. The two streams fail each on its own.
#[test]
fn a_failed_write_stops_the_program_when_nothing_absorbs_it() -> TestResult {
    verify_exit_codes(
        "console_closed_turns",
        &[
            ("l", 0),
            ("e", 0),
            ("l,l,e", 0),
            ("l|e", 0),
            ("l,w", 0),
            ("w,l", 0),
            ("e,f", 0),
            ("w", 1),
            ("f", 1),
            ("w,e", 1),
            ("l,f", 1),
            ("l|l", 1),
            ("e|e", 1),
            ("l|w", 1),
            ("w,l|l", 1),
        ],
    )
}

/// Behaviour, against Node: the same in a program with no event loop, which
/// has one turn.
///
/// The program ends with a `console.log`, so a failed `write` to standard
/// output is absorbed and one to standard error is not.
#[test]
fn a_program_without_an_event_loop_has_one_turn() -> TestResult {
    verify_exit_codes(
        "console_closed_sync",
        &[
            ("l", 0),
            ("e", 0),
            ("w", 0),
            ("e,f", 0),
            ("f", 1),
            ("l,f", 1),
        ],
    )
}

/// Behaviour, against Node: `console.error`, `process.stdout` and their
/// methods passed around as values, with bytes, an encoding, a callback and a
/// chunk of the wrong type.
#[test]
fn a_console_method_is_a_value() -> TestResult {
    verify_streams("console_values")
}
