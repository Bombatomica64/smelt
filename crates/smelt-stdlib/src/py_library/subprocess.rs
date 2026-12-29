//! `subprocess`.
//!
//! Whether the streams are texts or `bytes` is what a call writes (`text=True`), so a
//! function has an overload for each way to write it, as in typeshed.

use super::PyLibraryKind::{Function, Method, Property};
use super::PyLibraryRow;

/// The parameters of `run`, whose streams are read as `$own` says.
macro_rules! run {
    ($own:literal) => {
        concat!(
            "(args: Command, *, stdin: Stream = None, stdout: Stream = None, stderr: Stream = None, capture_output: bool = False, shell: bool = False, cwd: StrPath | None = None, timeout: Seconds = None, check: bool = False, env: dict[str, str] | None = None, ",
            $own
        )
    };
}

/// The parameters of `check_output`, whose streams are read as `$own` says.
macro_rules! check_output {
    ($own:literal) => {
        concat!(
            "(args: Command, *, stdin: Stream = None, stderr: Stream = None, shell: bool = False, cwd: StrPath | None = None, timeout: Seconds = None, env: dict[str, str] | None = None, ",
            $own
        )
    };
}

/// The signature of `call` and `check_call`, which read no stream.
const CALL: &str = "(args: Command, *, stdin: Stream = None, stdout: Stream = None, stderr: Stream = None, shell: bool = False, cwd: StrPath | None = None, timeout: Seconds = None, env: dict[str, str] | None = None, text: Unused = None) -> int";

/// A function that runs a program.
const fn runs(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Function, name, signature, rust).calls_nothing()
}

/// What an object tells of itself.
const fn tells(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Property, name, signature, rust).only_answers()
}

/// The rows of `subprocess`.
pub(super) const ROWS: &[PyLibraryRow] = &[
    runs(
        "subprocess.run",
        run!(
            "input: str | None = None, encoding: str | None = None, errors: str | None = None, text: Literal[True], universal_newlines: Unused = None) -> CompletedProcess[str]"
        ),
        "SmeltPyProcess::run_text",
    ),
    runs(
        "subprocess.run",
        run!(
            "input: str | None = None, encoding: str, errors: str | None = None, text: Unused = None, universal_newlines: Unused = None) -> CompletedProcess[str]"
        ),
        "SmeltPyProcess::run_text",
    ),
    runs(
        "subprocess.run",
        run!(
            "input: str | None = None, encoding: str | None = None, errors: str, text: Unused = None, universal_newlines: Unused = None) -> CompletedProcess[str]"
        ),
        "SmeltPyProcess::run_text",
    ),
    runs(
        "subprocess.run",
        run!(
            "input: str | None = None, encoding: str | None = None, errors: str | None = None, universal_newlines: Literal[True], text: Unused = None) -> CompletedProcess[str]"
        ),
        "SmeltPyProcess::run_text",
    ),
    runs(
        "subprocess.run",
        run!(
            "input: bytes | None = None, encoding: Literal[None] = None, errors: Literal[None] = None, text: Literal[False, None] = None, universal_newlines: Literal[False, None] = None) -> CompletedProcess[bytes]"
        ),
        "SmeltPyProcess::run_bytes",
    ),
    runs(
        "subprocess.check_output",
        check_output!(
            "input: str | None = None, encoding: str | None = None, errors: str | None = None, text: Literal[True], universal_newlines: Unused = None) -> str"
        ),
        "SmeltPyProcess::output_text",
    ),
    runs(
        "subprocess.check_output",
        check_output!(
            "input: str | None = None, encoding: str, errors: str | None = None, text: Unused = None, universal_newlines: Unused = None) -> str"
        ),
        "SmeltPyProcess::output_text",
    ),
    runs(
        "subprocess.check_output",
        check_output!(
            "input: str | None = None, encoding: str | None = None, errors: str, text: Unused = None, universal_newlines: Unused = None) -> str"
        ),
        "SmeltPyProcess::output_text",
    ),
    runs(
        "subprocess.check_output",
        check_output!(
            "input: str | None = None, encoding: str | None = None, errors: str | None = None, universal_newlines: Literal[True], text: Unused = None) -> str"
        ),
        "SmeltPyProcess::output_text",
    ),
    runs(
        "subprocess.check_output",
        check_output!(
            "input: bytes | None = None, encoding: Literal[None] = None, errors: Literal[None] = None, text: Literal[False, None] = None, universal_newlines: Literal[False, None] = None) -> bytes"
        ),
        "SmeltPyProcess::output_bytes",
    ),
    runs("subprocess.call", CALL, "SmeltPyProcess::call"),
    runs("subprocess.check_call", CALL, "SmeltPyProcess::check_call"),
    tells(
        "subprocess.CompletedProcess.args",
        "(self) -> object",
        "SmeltPyCompleted::args",
    )
    .never_raises(),
    tells(
        "subprocess.CompletedProcess.returncode",
        "(self) -> int",
        "SmeltPyCompleted::status",
    )
    .never_raises(),
    tells(
        "subprocess.CompletedProcess.stdout",
        "(self: CompletedProcess[str]) -> str",
        "SmeltPyCompleted::output",
    ),
    tells(
        "subprocess.CompletedProcess.stdout",
        "(self: CompletedProcess[bytes]) -> bytes",
        "SmeltPyCompleted::output",
    ),
    tells(
        "subprocess.CompletedProcess.stderr",
        "(self: CompletedProcess[str]) -> str",
        "SmeltPyCompleted::errors",
    ),
    tells(
        "subprocess.CompletedProcess.stderr",
        "(self: CompletedProcess[bytes]) -> bytes",
        "SmeltPyCompleted::errors",
    ),
    PyLibraryRow::new(
        Method,
        "subprocess.CompletedProcess.check_returncode",
        "(self) -> None",
        "SmeltPyCompleted::check",
    )
    .calls_nothing(),
    tells(
        "subprocess.CalledProcessError.returncode",
        "(self) -> int",
        "SmeltPyException::process_status",
    ),
    tells(
        "subprocess.CalledProcessError.cmd",
        "(self) -> object",
        "SmeltPyException::process_command",
    ),
    tells(
        "subprocess.CalledProcessError.output",
        "(self) -> object",
        "SmeltPyException::process_output",
    ),
    tells(
        "subprocess.CalledProcessError.stdout",
        "(self) -> object",
        "SmeltPyException::process_output",
    ),
    tells(
        "subprocess.CalledProcessError.stderr",
        "(self) -> object",
        "SmeltPyException::process_errors",
    ),
    tells(
        "subprocess.TimeoutExpired.timeout",
        "(self) -> float",
        "SmeltPyException::process_limit",
    ),
];
