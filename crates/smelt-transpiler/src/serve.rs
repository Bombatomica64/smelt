//! `smelt serve`: many commands in one process.
//!
//! The parity harness builds two thousand small projects. A process for each
//! parses the TypeScript standard library again, which costs as much as building
//! most of them.

use std::env;
use std::io::{self, Write as _};

use clap::Parser as _;

use crate::CliResult;
use crate::cli_parser::Args;

/// Runs each command read from standard input with `run`, until the input ends.
///
/// A line is a JSON array: the directory to start in, then the arguments of
/// `smelt`. The command writes what it always writes, which may not end a line.
/// Then a line break and the line `served ok` or `served failed` on standard output
/// end its answer. A panic ends the process, as it ends that of a single command.
pub(crate) fn serve(run: impl Fn(Args) -> CliResult<()>) -> CliResult<()> {
    for line in io::stdin().lines() {
        let request: Vec<String> = serde_json::from_str(&line?)?;
        let (directory, arguments) = request.split_first().ok_or("an empty request")?;
        env::set_current_dir(directory)?;
        let outcome = Args::try_parse_from(
            std::iter::once("smelt").chain(arguments.iter().map(String::as_str)),
        )
        .map_err(Into::into)
        .and_then(&run);
        let answer = match outcome {
            Ok(()) => "served ok",
            Err(error) => {
                writeln!(io::stderr().lock(), "Error: {error:?}")?;
                "served failed"
            }
        };
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "\n{answer}")?;
        stdout.flush()?;
    }
    Ok(())
}
