//! Running `smelt` commands in processes that outlive one command.
//!
//! A `smelt` that starts parses the TypeScript standard library, which costs as much
//! as building most fixtures. `smelt serve` keeps it, so each test thread takes
//! an idle server, or starts one, and gives it back for the next test. Where each test
//! has a process of its own, the servers can outlive it ([`pool`]).

#[cfg(target_os = "linux")]
mod pool;

use std::{
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Mutex, PoisonError},
};

use super::{TempProject, TestResult};

/// What a command wrote, and whether it succeeded.
pub(crate) struct Ran {
    /// Whether the command succeeded.
    pub(crate) success: bool,
    /// Its standard output.
    pub(crate) stdout: String,
    /// Its standard error.
    pub(crate) stderr: String,
}

/// One `smelt serve` process. It ends when its input closes, with this process
/// at the latest.
struct Server {
    /// The process.
    child: Child,
    /// Where requests are written.
    requests: ChildStdin,
    /// The standard output of the commands, each ended by a line break and a
    /// `served` line.
    answers: BufReader<ChildStdout>,
    /// The standard error of the commands, read up to the last command.
    errors: fs::File,
}

/// The servers no test is using.
static IDLE: Mutex<Vec<Server>> = Mutex::new(Vec::new());

/// Runs `bin` with `args` in `directory`, as a process of its own would.
pub(crate) fn run(bin: &Path, directory: &Path, args: &[&str]) -> TestResult<Ran> {
    // The command-line tests are about the process too.
    #[cfg(target_os = "linux")]
    if let Some(shared) = std::env::var_os("SMELT_SHARED_SERVERS").filter(|name| !name.is_empty())
        && env!("CARGO_CRATE_NAME") != "cli"
    {
        return pool::Shared::take(Path::new(&shared), bin)?
            .answer(&request(directory, args)?, pool::PATIENCE);
    }
    let idle = IDLE.lock().unwrap_or_else(PoisonError::into_inner).pop();
    let mut server = match idle {
        Some(server) => server,
        None => Server::start(bin)?,
    };
    let (ran, alive) = server.answer(directory, args)?;
    if alive {
        IDLE.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(server);
    }
    Ok(ran)
}

/// The line that asks for the command `args` in `directory`.
fn request(directory: &Path, args: &[&str]) -> TestResult<String> {
    let start_in = directory.to_str().ok_or("a directory that is not UTF-8")?;
    let words: Vec<&str> = std::iter::once(start_in)
        .chain(args.iter().copied())
        .collect();
    Ok(serde_json::to_string(&words)?)
}

impl Server {
    /// Starts a server.
    fn start(bin: &Path) -> TestResult<Self> {
        // Standard error goes through a file: read from a second pipe, it would
        // need a thread to keep a talkative command from blocking.
        let folder = TempProject::new()?;
        fs::create_dir_all(folder.path())?;
        let log = folder.path().join("stderr");
        let written = fs::File::options().create(true).append(true).open(&log)?;
        let errors = fs::File::open(&log)?;
        let mut child = Command::new(bin)
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(written)
            .spawn()?;
        let requests = child.stdin.take().ok_or("no standard input")?;
        let answers = BufReader::new(child.stdout.take().ok_or("no standard output")?);
        Ok(Self {
            child,
            requests,
            answers,
            errors,
        })
    }

    /// Runs one command, and says whether the server can take another: a command
    /// that panics takes its server with it.
    fn answer(&mut self, directory: &Path, args: &[&str]) -> TestResult<(Ran, bool)> {
        writeln!(self.requests, "{}", request(directory, args)?)?;
        let mut stdout = String::new();
        let served = loop {
            let start = stdout.len();
            if self.answers.read_line(&mut stdout)? == 0 {
                break None;
            }
            let success = match stdout.get(start..) {
                Some("served ok\n") => true,
                Some("served failed\n") => false,
                _ => continue,
            };
            stdout.truncate(start);
            stdout.pop();
            break Some(success);
        };
        if served.is_none() {
            self.child.wait()?;
        }
        let mut stderr = String::new();
        self.errors.read_to_string(&mut stderr)?;
        Ok((
            Ran {
                success: served.unwrap_or(false),
                stdout,
                stderr,
            },
            served.is_some(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ensure, ensure_eq, smelt_bin::smelt_bin};
    use super::*;

    /// A server answers each command as a process of its own does: in the command's
    /// directory, with nothing of the commands before it, also after one that
    /// failed. The report ends without a line break.
    #[test]
    fn a_server_answers_as_a_process_of_its_own() -> TestResult {
        let folder = TempProject::new()?;
        let [served_in, alone_in] = ["served", "alone"].map(|name| folder.path().join(name));
        for directory in [&served_in, &alone_in] {
            fs::create_dir_all(directory)?;
            fs::write(directory.join("prog.ts"), "console.log(1);\n")?;
        }
        let bin = smelt_bin()?;
        let mut server = Server::start(bin)?;
        let report = ["ts7-parity-report", "prog.ts", "--format", "json"];
        for args in [&["build"][..], &report, &["new", "project"], &["build"]] {
            let (ran, alive) = server.answer(&served_in, args)?;
            let alone = Command::new(bin)
                .current_dir(&alone_in)
                .args(args)
                .output()?;
            ensure(alive, format!("{args:?} ended the server"))?;
            ensure_eq(
                &(ran.success, ran.stdout, ran.stderr),
                &(
                    alone.status.success(),
                    String::from_utf8(alone.stdout)?,
                    String::from_utf8(alone.stderr)?,
                ),
                format!("{args:?}, served and alone"),
            )?;
        }
        ensure(
            served_in.join("project/Smelt.toml").is_file(),
            "a new project belongs in the directory of its command",
        )
    }
}
