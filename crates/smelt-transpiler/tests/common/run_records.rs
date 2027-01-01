//! Which runtime functions the program of each test ran, for
//! `scripts/parity.sh changed`.
//!
//! With `SMELT_PARITY_RECORDS=<file>` each program a test builds adds a line to that
//! file ([`smelt_parity_tests::records`]). One that prints the same each time runs
//! once more for it, with a breakpoint on each function; another one, or one a test
//! runs in its own way, counts as running all it contains. No test fails for its
//! record: a test without one just runs whatever the edit was.

use std::{
    cell::Cell,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use smelt_parity_tests::{
    records::{Again, Writer},
    trace::Configure,
};

use super::{program_run_limit, workspace_root};

thread_local! {
    /// Whether the program being checked does the same in each run.
    static REPEATS: Cell<bool> = const { Cell::new(false) };
}

/// What a test does with a program it built.
pub(super) enum Runs<'a> {
    /// Runs it once, with these settings.
    Once(&'a Configure<'a>),
    /// Runs it in its own way.
    InItsWay,
    /// Not known: it is optimized, so functions are missing from its symbols, or
    /// nobody built it.
    Unknown,
}

/// Runs `check` on a program that does the same in each run when `repeats`.
pub(super) fn checking<T>(repeats: bool, check: impl FnOnce() -> T) -> T {
    let before = REPEATS.replace(repeats);
    let result = check();
    REPEATS.set(before);
    result
}

/// Records the program this thread's test generated beside `manifest`.
pub(super) fn add(manifest: &Path, binary: Option<&Path>, runs: &Runs<'_>) {
    static WRITER: OnceLock<io::Result<Writer>> = OnceLock::new();
    let Some(file) = std::env::var_os("SMELT_PARITY_RECORDS").filter(|name| !name.is_empty())
    else {
        return;
    };
    let writer = WRITER.get_or_init(|| {
        let runtime = match std::env::var_os("SMELT_RUNTIME_DIR") {
            Some(live) if !live.is_empty() => PathBuf::from(live),
            _ => workspace_root()?.join("crates/smelt-runtime/src/runtime"),
        };
        Writer::open(Path::new(&file), &runtime)
    });
    let thread = std::thread::current();
    let test = thread.name().unwrap_or("unnamed");
    let folder = manifest.parent().unwrap_or(manifest);
    let result = writer
        .as_ref()
        .map_err(|error| io::Error::other(error.to_string()))
        .and_then(|to| {
            let known = match (binary, runs) {
                (Some(built), Runs::Once(configure)) if REPEATS.get() => {
                    let limit = program_run_limit();
                    to.add(test, folder, built, Some(Again { configure, limit }))
                }
                (Some(built), Runs::Once(_) | Runs::InItsWay) => to.add(test, folder, built, None),
                _ => return to.add_unbuilt(test, folder),
            };
            known.or_else(|_| to.add_unbuilt(test, folder))
        });
    if let Err(error) = result {
        let _ignored = writeln!(io::stderr(), "[parity-records] {test}: {error}");
    }
}
