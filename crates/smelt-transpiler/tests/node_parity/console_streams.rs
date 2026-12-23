//! What goes to standard output and what to standard error.

use std::fs;

use crate::build_fixture;
use crate::common::{
    TestResult, cargo_run_manifest_streams, ensure_eq, node_runs_typescript,
    node_typescript_streams_in_zone, workspace_root,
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
    let generated = cargo_run_manifest_streams(&project.path().join("dist/Cargo.toml"))?;
    ensure_eq(&generated, &expected, format!("the streams of {name}"))
}

/// Behaviour, against Node: `console.error` and `warn` go to standard error,
/// `log`, `info` and `debug` to standard output, and `process.stdout.write`
/// writes its text as it is, with no newline, and answers `true`.
#[test]
fn each_console_method_writes_to_its_stream() -> TestResult {
    verify_streams("console_streams")
}

/// Behaviour, against Node: `console.error`, `process.stdout` and their
/// methods passed around as values, with bytes, an encoding, a callback and a
/// chunk of the wrong type.
#[test]
fn a_console_method_is_a_value() -> TestResult {
    verify_streams("console_values")
}
