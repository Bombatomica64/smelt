//! `smelt serve` processes that outlive the test process that started them.
//!
//! nextest gives each test a process, so a server of its own serves one test. With
//! `SMELT_SHARED_SERVERS=<folder>` the servers are kept there instead, each in a folder
//! with its files: `in`, a named pipe that only the server reads; `out` and `err`, what it
//! wrote for the last command; `busy` while it has one. A test holds the folder's lock
//! while it asks, and takes another folder when the lock is taken, so none waits.
//!
//! A server that did not finish a command (it panicked, it hangs, its test was killed) is
//! never asked again: the next test that finds `busy` ends it and starts another.
//!
//! What a server prints must not depend on what it built before. The nightly run has no
//! shared servers, and would show a difference.

use std::{
    fs, io,
    io::Write as _,
    os::unix::{
        fs::{MetadataExt as _, OpenOptionsExt as _},
        process::CommandExt as _,
    },
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use super::{Ran, TestResult};

/// Opening a pipe nobody reads fails with this, rather than wait for a reader.
const NONBLOCK: i32 = 0o4000;

/// How many commands a server takes. Its memory grows by 0.6 MB with each program: from
/// 200 MB to 410 after 200 of them.
const COMMANDS: u64 = 200;

/// How long a command may take. The slowest takes seconds.
pub(super) const PATIENCE: Duration = Duration::from_secs(300);

/// How long a killed process may take to end.
const END: Duration = Duration::from_secs(10);

/// A server, and the sole right to ask it.
pub(super) struct Shared {
    /// Where its files are.
    folder: PathBuf,
    /// The held lock.
    _lock: fs::File,
}

impl Shared {
    /// A server of `bin` that no other test is asking, in `pool`.
    pub(super) fn take(pool: &Path, bin: &Path) -> TestResult<Self> {
        // A `smelt` built since is another file, or another version of it.
        let about = fs::metadata(bin)?;
        let (inode, size) = (about.ino(), about.size());
        let built = format!("{inode}-{size}-{}-{}", about.mtime(), about.mtime_nsec());
        for number in 0_u32.. {
            let folder = pool.join(format!("{built}-{number}"));
            fs::create_dir_all(&folder)?;
            let lock = fs::File::create(folder.join("lock"))?;
            if lock.try_lock().is_err() {
                continue;
            }
            let server = Self {
                folder,
                _lock: lock,
            };
            let asked = fs::metadata(server.file("asked")).map_or(0, |file| file.len());
            if server.file("busy").exists() || asked >= COMMANDS {
                server.end()?;
            }
            if !server.is_alive() {
                server.start(bin)?;
            }
            return Ok(server);
        }
        Err("no free server".into())
    }

    /// One of its files.
    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// The pipe it reads, when it is there to read it.
    fn requests(&self) -> io::Result<fs::File> {
        let mut options = fs::File::options();
        options.write(true).custom_flags(NONBLOCK);
        options.open(self.file("in"))
    }

    /// Whether the process is there.
    fn is_alive(&self) -> bool {
        self.requests().is_ok()
    }

    /// Ends the process and those it started: they hold the pipe too.
    fn end(&self) -> TestResult {
        let start = Instant::now();
        while self.is_alive() {
            if start.elapsed() > END {
                return Err(format!("{} does not end", self.folder.display()).into());
            }
            // A server that has just started has not written its number yet.
            if let Ok(process) = fs::read_to_string(self.file("process")) {
                let group = format!("-{}", process.trim());
                Command::new("kill")
                    .args(["-KILL", "--", &group])
                    .output()?;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    /// Starts a process.
    fn start(&self, bin: &Path) -> TestResult {
        for name in ["in", "busy", "asked", "process"] {
            match fs::remove_file(self.file(name)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        let made = Command::new("mkfifo").arg(self.file("in")).status()?;
        if !made.success() {
            return Err("mkfifo failed".into());
        }
        // It has both ends, so that its input does not end with a test.
        let input = fs::File::options()
            .read(true)
            .write(true)
            .open(self.file("in"))?;
        let [out, err] = ["out", "err"].map(|name| {
            let mut options = fs::File::options();
            options.create(true).append(true).open(self.file(name))
        });
        // It writes its number itself: this test can be killed at any time.
        Command::new("sh")
            .args(["-c", r#"echo $$ > process; exec "$0" serve"#])
            .arg(bin)
            // Not in the group of this test, which ends with it.
            .process_group(0)
            .current_dir(&self.folder)
            .stdin(input)
            .stdout(out?)
            .stderr(err?)
            .spawn()?;
        Ok(())
    }

    /// Runs the command in `request`. Without an answer in `patience` it has failed.
    pub(super) fn answer(&self, request: &str, patience: Duration) -> TestResult<Ran> {
        let start = Instant::now();
        for name in ["out", "err", "busy"] {
            fs::write(self.file(name), "")?;
        }
        let mut asked = fs::File::options()
            .create(true)
            .append(true)
            .open(self.file("asked"))?;
        asked.write_all(b".")?;
        self.requests()?
            .write_all(format!("{request}\n").as_bytes())?;
        let (stdout, success) = loop {
            // Asked first: what it wrote before it ended is then there.
            let is_alive = self.is_alive();
            let text = fs::read(self.file("out"))?;
            let ending = |line: &str| text.strip_suffix(format!("\n{line}\n").as_bytes());
            if let Some(stdout) = ending("served ok") {
                break (stdout.to_vec(), Some(true));
            }
            if let Some(stdout) = ending("served failed") {
                break (stdout.to_vec(), Some(false));
            }
            if !is_alive {
                break (text, None);
            }
            if start.elapsed() > patience {
                return Err(format!("no answer in {patience:?} to {request}").into());
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let stderr = fs::read_to_string(self.file("err"))?;
        if success.is_some() {
            fs::remove_file(self.file("busy"))?;
        }
        Ok(Ran {
            success: success.unwrap_or(false),
            stdout: String::from_utf8(stdout)?,
            stderr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{TempProject, ensure, ensure_eq};
    use super::*;

    /// A stand-in for `smelt` that answers with its name and process, and does what
    /// `panic`, `hang` and `die` say.
    fn stand_in(folder: &Path, name: &str) -> TestResult<PathBuf> {
        use std::os::unix::fs::PermissionsExt as _;
        let bin = folder.join("smelt");
        fs::write(
            folder.join("new"),
            format!(
                "#!/bin/bash\nwhile read -r line; do case $line in\n\
                 panic) echo part; echo why >&2; exit 101 ;;\n\
                 hang) sleep 1000 ;;\n\
                 die) kill -KILL $$ ;;\n\
                 *) echo \"{name} $$ $line\"; echo; echo served ok ;;\n\
                 esac; done\n"
            ),
        )?;
        fs::set_permissions(folder.join("new"), fs::Permissions::from_mode(0o755))?;
        fs::rename(folder.join("new"), &bin)?;
        Ok(bin)
    }

    /// The words of the answer to `request`: the server's name, process and the request.
    fn ask(pool: &Path, bin: &Path, request: &str) -> TestResult<Vec<String>> {
        let ran = Shared::take(pool, bin)?.answer(request, END)?;
        ensure(ran.success, ran.stderr)?;
        Ok(ran.stdout.split_whitespace().map(str::to_owned).collect())
    }

    /// Ends the servers in `pool`.
    fn end_all(pool: &Path) -> TestResult {
        for entry in fs::read_dir(pool)? {
            let folder = entry?.path();
            let lock = fs::File::create(folder.join("lock"))?;
            Shared {
                folder,
                _lock: lock,
            }
            .end()?;
        }
        Ok(())
    }

    /// Runs `check` with a pool and a stand-in.
    fn with_pool(check: impl FnOnce(&Path, &Path, &Path) -> TestResult) -> TestResult {
        let folder = TempProject::new()?;
        let pool = folder.path().join("pool");
        fs::create_dir_all(&pool)?;
        let bin = stand_in(folder.path(), "first")?;
        let result = check(folder.path(), &pool, &bin);
        end_all(&pool)?;
        result
    }

    /// A command that ends its server, or that a killed test left unfinished, fails alone.
    #[test]
    fn a_server_that_did_not_finish_is_replaced() -> TestResult {
        with_pool(|_, pool, bin| {
            let first = ask(pool, bin, "one")?;
            ensure_eq(&ask(pool, bin, "one")?, &first, "the same server")?;
            for ends in ["panic", "die"] {
                let ran = Shared::take(pool, bin)?.answer(ends, END)?;
                ensure(!ran.success, format!("{ends} counts as a success"))?;
                if ends == "panic" {
                    ensure_eq(&(&*ran.stdout, &*ran.stderr), &("part\n", "why\n"), ends)?;
                }
                ensure_eq(&ask(pool, bin, "two")?.len(), &3, format!("after {ends}"))?;
            }
            let before = ask(pool, bin, "three")?;
            let hung = Shared::take(pool, bin)?.answer("hang", Duration::from_millis(50));
            ensure(hung.is_err(), "no answer counts as one")?;
            let after = ask(pool, bin, "three")?;
            ensure(after != before, "the hung server answered")?;
            ensure_eq(&fs::read_dir(pool)?.count(), &1, "servers")
        })
    }

    /// Nobody waits for a server, and nobody is given that of another `smelt`.
    #[test]
    fn a_server_is_free_and_of_this_smelt() -> TestResult {
        with_pool(|folder, pool, bin| {
            let first = ask(pool, bin, "one")?;
            let held = Shared::take(pool, bin)?;
            held.requests()?.write_all(b"hang\n")?;
            ensure(ask(pool, bin, "one")? != first, "a server that is asked")?;
            drop(held);
            let rebuilt = stand_in(folder, "other")?;
            let name = ask(pool, &rebuilt, "one")?.into_iter().next();
            ensure_eq(
                &name.as_deref(),
                &Some("other"),
                "the server of an old smelt",
            )
        })
    }
}
