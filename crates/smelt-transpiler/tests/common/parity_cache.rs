//! Content-addressed parity test results: which checks already passed.
//!
//! Parity tests (`node_parity_tests`, `python_parity_tests`, end-to-end
//! examples) spend most of their time running `cargo build` on generated crates
//! whose text did not change for the current edit. A check is keyed by a
//! SHA-256 over every generated file, every project input file, toolchain
//! identity, build profile/flags, command arguments, stdin, environment
//! overrides, comparison mode and the expected output, so a key names one
//! outcome. Only passing runs are recorded, after output comparison succeeded.
//!
//! Results live in two places ([`ParityStores`]):
//!
//! * **The local cache**, a directory shared across worktrees that every run
//!   reads and writes. Off under `CI` and with `SMELT_PARITY_CACHE=0`.
//! * **The manifest**, a text file: one header line, then one verified key per
//!   line. `SMELT_PARITY_MANIFEST_WRITE=<file>` appends the key of each check
//!   that really ran and passed; `SMELT_PARITY_MANIFEST_READ=<file>` skips the
//!   checks a manifest lists and never writes to it. CI writes it on `main`,
//!   where every check runs, and reads it on ordinary pull requests
//!   (`.github/workflows/ci.yml`, `scripts/parity_manifest.py`).
//!
//! `smelt build` and every assertion on the emitted Rust run each time either
//! way: only the nested `cargo build`, the run and the Node/`CPython` oracle
//! are skipped.
//!
//! With `SMELT_PARITY_KNOWN_ONLY=1` no program runs: a check no store lists is an
//! error, so the tests that fail are the ones whose program changed since it last
//! passed (`scripts/parity.sh changed`). With `SMELT_PARITY_NEW_PIECES=<file>` such a
//! check adds a line to that file instead, and its test goes on to the next program:
//! the test's name and those pieces of the program ([`pieces`]) that no program that
//! passed had. A pass is recorded with its pieces, in a file beside
//! the manifest (`.pieces` for its extension) and in one of the local cache.
//!
//! # Unpinned generated `Cargo.toml` dependencies
//!
//! Generated parity crates emit semver requirements in `dist/Cargo.toml`
//! without a `dist/Cargo.lock`. Whenever `dist/Cargo.lock` exists it is hashed
//! into the key; when absent, Cargo resolves semver-compatible versions, and a
//! recorded pass speaks for the versions of its day. Upstream crates.io changes
//! are caught by CI's full and nightly runs, which read neither store.
//!
//! Programs that may read the clock, random numbers, the network, process
//! environment, argv, stdin or files outside their project folder are run every
//! time: their key is not [`Key::repeatable`]. The local cache still remembers
//! that this text passed, to answer whether an edit changed it.
//!
//! With the local cache on, `smelt build` also finds there what the host runtime
//! answered when it ran the definition-time code of the same project
//! ([`ParityStores::share_evaluations`]).

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) is correct for a helper module shared across test binaries; plain pub trips unreachable_pub instead"
)]

use std::{
    collections::HashSet,
    env, fmt, fs,
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use sha2::{Digest as _, Sha256};

mod pieces;

use super::{TestResult, nested_rustc, run_records};

/// Schema version mixed into generated-crate cache keys.
///
/// Bump this whenever the test harness changes how generated crates are built
/// or invoked (`build_generated_artifacts`, `BuildSlot`, `CARGO_INCREMENTAL`,
/// default flags or environment in `tests/common/mod.rs`).
const CRATE_CACHE_SCHEMA: &str = "smelt-parity-crate-v5";

/// The helpers that build and run generated crates, hashed into the manifest
/// header: a pull request that edits them reads no result `main` recorded with
/// the old ones, whether or not it bumped [`CRATE_CACHE_SCHEMA`].
const HARNESS_SOURCE: &str = include_str!("mod.rs");

/// Schema version mixed into Node/Python oracle cache keys.
///
/// Bump this whenever `node_typescript_streams_in_zone` or the Python oracle
/// flags change.
const ORACLE_CACHE_SCHEMA: &str = "smelt-parity-oracle-v2";

/// Default maximum disk budget for the shared cache directory, in mebibytes.
const DEFAULT_MAX_CACHE_MB: u64 = 256;

/// Size of the local list of pieces past which it starts over. One run of every suite
/// makes about 8 MB.
const MAX_PIECES_BYTES: u64 = 64 << 20;

/// Eviction runs once per this many writes so concurrent runs stay cheap.
const PRUNE_EVERY_WRITES: usize = 64;

/// Build-affecting environment variables included in every crate cache key.
const BUILD_ENV_VARS: &[&str] = &[
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "CARGO_PROFILE_DEV_DEBUG",
    "CARGO_PROFILE_DEV_OPT_LEVEL",
    "CARGO_PROFILE_DEV_STRIP",
    "CARGO_PROFILE_DEV_CODEGEN_BACKEND",
    "CARGO_PROFILE_RELEASE_LTO",
    "CARGO_PROFILE_RELEASE_OPT_LEVEL",
    "CARGO_PROFILE_RELEASE_CODEGEN_UNITS",
    "CARGO_UNSTABLE_CODEGEN_BACKEND",
];

/// The build settings every generated crate gets, whatever the environment says:
/// CI's (`.github/workflows/ci.yml`), so what passed there is known here, and no
/// build spends time on debug information nobody reads.
pub(super) const GENERATED_PROFILE: &[(&str, &str)] = &[
    ("CARGO_PROFILE_DEV_DEBUG", "0"),
    ("CARGO_PROFILE_DEV_STRIP", "debuginfo"),
];

/// Folder of a project, and of its generated crate, for what `smelt build` recorded
/// while it evaluated the program's classes. Neither Cargo nor the program reads it,
/// and it names the project's temporary folder, which is another one in every run.
const SPECIALIZATION_RECORDS: &str = ".smelt";

/// Generated `Cargo.toml` dependencies whose presence marks a crate uncacheable
/// (randomness, networking, databases, CLI argument parsing).
const IMPURE_CARGO_DEPS: &[&str] = &[
    "rand",
    "getrandom",
    "reqwest",
    "hyper",
    "hyper-util",
    "rusqlite",
    "uuid",
    "http",
    "http-body-util",
    "clap",
];

/// Python modules whose import marks a fixture uncacheable regardless of how
/// imported symbols are spelled at use sites (`import m`, `import m as n`,
/// `from m import x`, `from m.sub import y`).
const IMPURE_PYTHON_MODULES: &[&str] = &[
    "os",
    "sys",
    "time",
    "datetime",
    "random",
    "secrets",
    "uuid",
    "pathlib",
    "urllib",
    "http",
    "socket",
    "subprocess",
    "tempfile",
    "shutil",
    "glob",
    "signal",
    "platform",
    "getpass",
    "sqlite3",
    "multiprocessing",
];

/// Source-file tokens that indicate external state (clock, randomness,
/// filesystem, networking, environment, stdin or argv).
const IMPURE_SOURCE_TOKENS: &[&str] = &[
    // TypeScript / JavaScript
    "Date.now",
    "performance.now",
    "Math.random",
    "randomUUID",
    "getRandomValues",
    "crypto.",
    "console.time",
    "Temporal.Now",
    "process.env",
    "process.argv",
    "process.cwd",
    "process.stdin",
    "node:fs",
    "node:http",
    "node:https",
    "node:net",
    "node:child_process",
    "from \"fs\"",
    "from 'fs'",
    "require(\"fs\")",
    "require('fs')",
    "readFileSync",
    "writeFileSync",
    "readdirSync",
    "statSync",
    "mkdirSync",
    "unlinkSync",
    "rmSync",
    "fetch(",
    // Python builtins (module-level I/O/clock/randomness is caught by
    // `IMPURE_PYTHON_MODULES` on imports regardless of alias/from-import)
    "open(",
    "input(",
];

/// What a parity check verifies.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckKind {
    /// A generated crate prints the expected output.
    Crate,
    /// Node or `CPython` prints the expected output for the same source.
    Oracle,
}

impl CheckKind {
    /// The local cache directory holding this kind's entries.
    const fn bucket(self) -> &'static str {
        match self {
            Self::Crate => "crates",
            Self::Oracle => "oracles",
        }
    }
}

/// The local cache directory of the checks that are not [`Key::repeatable`].
const UNREPEATABLE: &str = "unrepeatable";

/// The local cache directory of [`ParityStores::share_evaluations`].
const EVALUATED: &str = "evaluated";

/// What identifies a check.
#[derive(Clone)]
struct Key {
    /// SHA-256 over everything the harness knows of the check.
    hash: String,
    /// Whether that is all its result depends on: a program that may read the
    /// clock, for one, can pass today and fail tomorrow.
    repeatable: bool,
}

impl Key {
    /// The local cache directory of this key: one no run looks in to skip a check,
    /// when a pass says nothing about the next run.
    const fn bucket(&self, kind: CheckKind) -> &'static str {
        if self.repeatable {
            kind.bucket()
        } else {
            UNREPEATABLE
        }
    }
}

/// How a check met the stores.
#[derive(Clone, Copy)]
enum Outcome {
    /// Already verified: skipped.
    Hit,
    /// Not verified yet: ran.
    Miss,
    /// Not repeatable, or no key: ran.
    Uncacheable,
}

/// Checks of one kind, by outcome.
#[derive(Default)]
struct Tally {
    /// Checks skipped because they already passed.
    hits: usize,
    /// Checks that ran because no store lists them.
    misses: usize,
    /// Checks that ran because the purity gate gave them no key.
    uncacheable: usize,
}

impl fmt::Display for Tally {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} hits, {} misses, {} uncacheable",
            self.hits, self.misses, self.uncacheable
        )
    }
}

/// Check counts, displayed as a single hand-over line.
#[derive(Default)]
struct Stats {
    /// Generated-crate checks.
    crates: Tally,
    /// Oracle checks.
    oracles: Tally,
}

impl fmt::Display for Stats {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "[parity-cache] crate: {} | oracle: {}",
            self.crates, self.oracles
        )
    }
}

impl Stats {
    /// Reads back a displayed line; anything else counts as zeros.
    fn parse(line: &str) -> Self {
        let mut numbers = line
            .split(|ch: char| !ch.is_ascii_digit())
            .filter_map(|digits| digits.parse::<usize>().ok());
        let mut tally = || Tally {
            hits: numbers.next().unwrap_or(0),
            misses: numbers.next().unwrap_or(0),
            uncacheable: numbers.next().unwrap_or(0),
        };
        Self {
            crates: tally(),
            oracles: tally(),
        }
    }

    /// Counts one check.
    const fn add(&mut self, kind: CheckKind, outcome: Outcome) {
        let tally = match kind {
            CheckKind::Crate => &mut self.crates,
            CheckKind::Oracle => &mut self.oracles,
        };
        let count = match outcome {
            Outcome::Hit => &mut tally.hits,
            Outcome::Miss => &mut tally.misses,
            Outcome::Uncacheable => &mut tally.uncacheable,
        };
        *count = count.saturating_add(1);
    }
}

/// The places parity results are looked up and recorded.
#[derive(Default)]
pub(crate) struct ParityStores {
    /// The local mutable cache directory.
    cache: Option<PathBuf>,
    /// The keys of the read-only manifest.
    verified: Option<HashSet<String>>,
    /// The manifest file real passes are appended to.
    record: Option<PathBuf>,
    /// A file holding the check counts of every process that shares it.
    stats_file: Option<PathBuf>,
    /// Whether a check no store lists is an error instead of a run.
    known_only: bool,
    /// Whether each program has to run, to be recorded (`run_records`).
    records: bool,
    /// Pieces of programs that passed, by the files that list them.
    passed_pieces: OnceLock<HashSet<String>>,
    /// Pieces this process has added to those files or found there.
    listed_pieces: Mutex<pieces::Listed>,
    /// The manifest file read, which names the file of its pieces.
    manifest: Option<PathBuf>,
    /// The file that gets the new pieces of each program not known to pass.
    new_pieces: Option<PathBuf>,
    /// This process's check counts.
    stats: Mutex<Stats>,
    /// Local cache writes of this process, for periodic size pruning.
    writes: AtomicUsize,
}

/// The stores the environment names, resolved once per process.
pub(crate) fn stores() -> &'static ParityStores {
    static STORES: OnceLock<ParityStores> = OnceLock::new();
    STORES.get_or_init(|| ParityStores::from_vars(|name| env::var(name).ok()))
}

impl ParityStores {
    /// The stores named by the environment variables `var` reads.
    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Self {
        let path = |name: &str| {
            var(name)
                .filter(|value| !value.trim().is_empty())
                .map(PathBuf::from)
        };
        Self {
            cache: resolve_cache_root(&var),
            verified: path("SMELT_PARITY_MANIFEST_READ").map(|file| read_manifest(&file)),
            manifest: path("SMELT_PARITY_MANIFEST_READ"),
            new_pieces: path("SMELT_PARITY_NEW_PIECES"),
            record: path("SMELT_PARITY_MANIFEST_WRITE"),
            stats_file: path("SMELT_PARITY_CACHE_STATS_FILE"),
            known_only: var("SMELT_PARITY_KNOWN_ONLY").is_some_and(|value| value == "1"),
            records: path("SMELT_PARITY_RECORDS").is_some(),
            ..Self::default()
        }
    }

    /// Gives the build of `project_root` the answers the host runtime gave to an
    /// earlier build of the same project.
    ///
    /// Running a project's definition-time code means starting `CPython`, and its
    /// answer depends on no other part of the compiler. (Node runs that of
    /// TypeScript, which no program of the suites has.) `smelt` keeps the answer
    /// in the project, under a key of the program and the guest; this puts that
    /// folder where the next temporary project finds it, one for each text of all
    /// the project's files and of the evaluator's sources. A program that may not
    /// answer the same twice gets none.
    pub(crate) fn share_evaluations(&self, project_root: &Path) -> TestResult {
        static EVALUATOR: OnceLock<Option<String>> = OnceLock::new();
        let sources_hash = EVALUATOR.get_or_init(|| {
            let sources = super::workspace_root()
                .ok()?
                .join("crates/smelt-specialize");
            hash_files(&collect_files_recursive(&sources, &["tests"]).ok()?)
        });
        let (Some(root), Some(evaluator)) = (&self.cache, sources_hash) else {
            return Ok(());
        };
        let files = collect_files_recursive(project_root, &["dist", SPECIALIZATION_RECORDS])?;
        let records = project_root.join(SPECIALIZATION_RECORDS);
        let has_python = files
            .iter()
            .any(|(path, _)| Path::new(path).extension().is_some_and(|kind| kind == "py"));
        if !has_python || project_files_are_impure(&files) || records.exists() {
            return Ok(());
        }
        let project = hash_files(&files).ok_or("a project of too many files")?;
        let shared = root.join(EVALUATED).join(evaluator).join(project);
        fs::create_dir_all(&shared)?;
        fs::create_dir(&records)?;
        std::os::unix::fs::symlink(shared, records.join("specialization-cache"))?;
        Ok(())
    }

    /// Runs `verify` (build, run and compare a generated crate) unless the same
    /// check already passed.
    pub(crate) fn check_crate(
        &self,
        input: &CrateRunKeyInput<'_>,
        verify: impl FnOnce() -> TestResult,
    ) -> TestResult {
        self.check_program(input, || crate_cache_key(input), verify)
    }

    /// Runs `verify`, which asks of a generated crate what its key does not say,
    /// whether or not it already passed.
    pub(crate) fn check_each_time(
        &self,
        input: &CrateRunKeyInput<'_>,
        verify: impl FnOnce() -> TestResult,
    ) -> TestResult {
        let key = || {
            crate_cache_key(input).map(|key| Key {
                repeatable: false,
                ..key
            })
        };
        self.check_program(input, key, verify)
    }

    /// Checks a generated crate, and notes what it is made of: with the passes when
    /// it passed, for `scripts/parity.sh changed` when it is not known to.
    fn check_program(
        &self,
        input: &CrateRunKeyInput<'_>,
        key: impl FnOnce() -> Option<Key>,
        verify: impl FnOnce() -> TestResult,
    ) -> TestResult {
        let program = key();
        let repeats = program.as_ref().is_some_and(|run| run.repeatable);
        let result = run_records::checking(repeats, || {
            self.check(CheckKind::Crate, || program.clone(), verify)
        });
        if self.known_only {
            let manifest = input.crate_dir.join("Cargo.toml");
            run_records::add(&manifest, None, &run_records::Runs::Unknown);
        }
        let beside = |file: &PathBuf| file.with_extension("pieces");
        let cached = self.cache.as_ref().map(|root| root.join("passed.pieces"));
        if result.is_err() {
            let Some(list) = self.listing() else {
                return result;
            };
            let passed = self.passed_pieces.get_or_init(|| {
                [self.manifest.as_ref().map(beside), cached]
                    .iter()
                    .flatten()
                    .flat_map(|file| pieces::read(file))
                    .collect()
            });
            if program.is_some_and(|known| passed.contains(&known.hash)) {
                return Ok(());
            }
            let made_of = pieces::of_crate(input.crate_dir, input.project_root)?;
            return list_unknown(list, made_of.difference(passed));
        }
        let stores = [self.record.as_ref().map(beside), cached];
        if stores.iter().any(Option::is_some) {
            let mut made_of = pieces::of_crate(input.crate_dir, input.project_root)?;
            // No manifest lists this program, since it has to run every time.
            made_of.extend(program.filter(|run| !run.repeatable).map(|run| run.hash));
            let mut listed = self
                .listed_pieces
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            for store in stores.iter().flatten() {
                pieces::add(&mut listed, store, &made_of)?;
            }
        }
        Ok(())
    }

    /// The file that lists what is not known to pass, when no program may run.
    fn listing(&self) -> Option<&Path> {
        self.new_pieces.as_deref().filter(|_| self.known_only)
    }

    /// Runs `verify` (run Node or `CPython` and compare) unless the same check
    /// already passed.
    pub(crate) fn check_oracle(
        &self,
        input: &OracleKeyInput<'_>,
        verify: impl FnOnce() -> TestResult,
    ) -> TestResult {
        let key = || oracle_cache_key(input, &runtime_version_text(input.tool));
        let result = self.check(CheckKind::Oracle, key, verify);
        // A listing asks what an edit changed. An edit to the source or to the expected
        // output is in the key of the program too, and another version of Node or
        // `CPython` than the one CI has is no edit.
        self.listing().map_or(result, |_| Ok(()))
    }

    /// The one path to every store: a check with no key is neither looked up nor
    /// recorded, one that is not repeatable is looked up only to say whether its
    /// text changed, and only a `run` that passed is recorded.
    fn check(
        &self,
        kind: CheckKind,
        key: impl FnOnce() -> Option<Key>,
        run: impl FnOnce() -> TestResult,
    ) -> TestResult {
        let verify = || self.ensure_may_run().and_then(|()| run());
        if self.cache.is_none() && self.verified.is_none() && self.record.is_none() {
            return verify();
        }
        let Some(check_key) = key() else {
            self.count(kind, Outcome::Uncacheable);
            return verify();
        };
        let may_skip = check_key.repeatable && !(self.records && kind == CheckKind::Crate);
        let passed = (may_skip || self.known_only) && self.has_passed(kind, &check_key);
        let outcome = match (check_key.repeatable, passed) {
            (false, _) => Outcome::Uncacheable,
            (true, true) => Outcome::Hit,
            (true, false) => Outcome::Miss,
        };
        self.count(kind, outcome);
        if passed {
            return Ok(());
        }
        verify()?;
        self.record_pass(kind, &check_key)
    }

    /// Refuses to run a program when only recorded passes count.
    pub(crate) fn ensure_may_run(&self) -> TestResult {
        if self.known_only {
            return Err("not known to pass, and SMELT_PARITY_KNOWN_ONLY runs no program".into());
        }
        Ok(())
    }

    /// Whether a store already lists `key`.
    fn has_passed(&self, kind: CheckKind, key: &Key) -> bool {
        if self
            .verified
            .as_ref()
            .is_some_and(|keys| keys.contains(&key.hash))
        {
            return true;
        }
        let Some(root) = &self.cache else {
            return false;
        };
        let path = entry_path(root, key.bucket(kind), &key.hash);
        let found = path.is_file();
        if found {
            touch_mtime(&path);
        }
        found
    }

    /// Records a check that ran and passed. The local cache is best effort; a
    /// manifest was asked for by name, so failing to write it is an error.
    fn record_pass(&self, kind: CheckKind, key: &Key) -> TestResult {
        if let Some(root) = &self.cache
            && atomic_write(&entry_path(root, key.bucket(kind), &key.hash), b"ok\n").is_ok()
        {
            self.maybe_prune(root);
        }
        if key.repeatable
            && let Some(path) = &self.record
        {
            append_verified(path, &key.hash).map_err(|error| {
                io::Error::other(format!(
                    "cannot record a pass in the parity manifest {}: {error}",
                    path.display()
                ))
            })?;
        }
        Ok(())
    }

    /// Counts one check here and in the shared stats file, and prints a concise
    /// milestone line to stderr.
    fn count(&self, kind: CheckKind, outcome: Outcome) {
        if let Some(path) = &self.stats_file {
            drop(open_locked(path).and_then(|mut file| {
                let mut text = String::new();
                file.read_to_string(&mut text)?;
                let mut shared = Stats::parse(&text);
                shared.add(kind, outcome);
                file.set_len(0)?;
                writeln!(file, "{shared}")
            }));
        }
        let Ok(mut stats) = self.stats.lock() else {
            return;
        };
        stats.add(kind, outcome);
        let line = stats.to_string();
        let crates = &stats.crates;
        let total = crates
            .hits
            .saturating_add(crates.misses)
            .saturating_add(crates.uncacheable);
        drop(stats);
        let milestone = total == 1
            || total.checked_rem(50) == Some(0)
            || env::var_os("SMELT_PARITY_CACHE_VERBOSE").is_some();
        if kind == CheckKind::Crate && milestone {
            let _ignored = writeln!(io::stderr(), "{line}");
        }
    }

    /// Periodically enforces [`max_cache_bytes`] under a non-blocking lock.
    fn maybe_prune(&self, root: &Path) {
        let count = self
            .writes
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        if count.checked_rem(PRUNE_EVERY_WRITES) != Some(0) {
            return;
        }
        let Ok(lock) = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join(".prune.lock"))
        else {
            return;
        };
        if lock.try_lock().is_ok() {
            drop(prune_to_budget(root, max_cache_bytes()));
        }
    }
}

/// Adds this test to `list`, with what it shows that nothing that passed did.
fn list_unknown<'a>(list: &Path, new: impl Iterator<Item = &'a String>) -> TestResult {
    let test = std::thread::current();
    let mut line = test.name().unwrap_or("unnamed").to_owned();
    for piece in new {
        line.push(' ');
        line.push_str(piece);
    }
    line.push('\n');
    open_locked(list)?.write_all(line.as_bytes())?;
    Ok(())
}

/// First line of a manifest: its keys mean something only to a run with the
/// same key schema, test harness and compiler.
fn manifest_header(rustc_version: &[u8]) -> String {
    format!(
        "# smelt-parity-manifest {CRATE_CACHE_SCHEMA} harness:{} rustc:{}",
        hex::encode(Sha256::digest(HARNESS_SOURCE)),
        hex::encode(Sha256::digest(rustc_version))
    )
}

/// The keys of the manifest at `path`. One that is missing, malformed or
/// written under another header verifies nothing, so every check runs.
fn read_manifest(path: &Path) -> HashSet<String> {
    let header = manifest_header(rustc_version_text());
    let keys = fs::read_to_string(path)
        .map_err(|error| error.to_string())
        .and_then(|text| parse_manifest(&text, &header));
    keys.unwrap_or_else(|reason| {
        let _ignored = writeln!(
            io::stderr(),
            "[parity-cache] manifest {} is not used: {reason}",
            path.display()
        );
        HashSet::new()
    })
}

/// The keys of manifest `text`, or why it cannot be used.
fn parse_manifest(text: &str, header: &str) -> Result<HashSet<String>, String> {
    let mut lines = text.lines();
    check_header(lines.next().unwrap_or(""), header)?;
    lines
        .map(|key| {
            if key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Ok(key.to_owned())
            } else {
                Err(format!("`{key}` is not a key"))
            }
        })
        .collect()
}

/// Refuses a manifest that starts with `found` and not with this run's `header`.
fn check_header(found: &str, header: &str) -> Result<(), String> {
    if found == header {
        return Ok(());
    }
    Err(format!("its header is `{found}`, this run's is `{header}`"))
}

/// Appends `key` to the manifest at `path`, starting it with this run's header.
/// It reads only the header of what is there: a key may be listed twice, which
/// `scripts/parity_manifest.py` drops.
fn append_verified(path: &Path, key: &str) -> io::Result<()> {
    let mut file = open_locked(path)?;
    let header = manifest_header(rustc_version_text());
    let mut found = String::new();
    BufReader::new(&file).read_line(&mut found)?;
    if found.is_empty() {
        return file.write_all(format!("{header}\n{key}\n").as_bytes());
    }
    check_header(found.trim_end(), &header).map_err(io::Error::other)?;
    file.write_all(format!("{key}\n").as_bytes())
}

/// Opens the file at `path`, created when missing, to read it and to write at its
/// end. Test processes and threads share it: whoever has it open holds its lock.
fn open_locked(path: &Path) -> io::Result<fs::File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::File::options()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

/// Unique sequence number for atomic temporary filenames within this process.
static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Inputs identifying a generated-crate execution for caching.
#[non_exhaustive]
pub(crate) struct CrateRunKeyInput<'a> {
    /// Directory holding the generated crate (`Cargo.toml`, `src/`, ...).
    pub(crate) crate_dir: &'a Path,
    /// Temporary project root holding the source fixtures and `Smelt.toml`.
    pub(crate) project_root: &'a Path,
    /// Cargo profile (`"dev"` or `"release"`).
    pub(crate) profile: &'a str,
    /// Test helper comparison mode (`"node-parity-zone"`, `"python-parity-dev"`, ...).
    pub(crate) comparison_mode: &'a str,
    /// Command-line arguments passed to the generated binary.
    pub(crate) args: &'a [&'a str],
    /// Standard input bytes passed to the generated binary.
    pub(crate) stdin: &'a [u8],
    /// Environment variables explicitly set for the generated binary.
    pub(crate) env: &'a [(&'a str, &'a str)],
    /// Environment variables explicitly unset for the generated binary.
    pub(crate) unset: &'a [&'a str],
    /// Standard output the generated binary must print.
    pub(crate) expected: &'a str,
}

/// The local cache directory, or `None` when it is disabled: under `CI`
/// (unless `SMELT_PARITY_CACHE` names an explicit directory) and whenever
/// `SMELT_PARITY_CACHE` is `0`, `false` or `off`.
fn resolve_cache_root(var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(value) = var("SMELT_PARITY_CACHE") {
        let trimmed = value.trim();
        if trimmed.is_empty()
            || trimmed == "0"
            || trimmed.eq_ignore_ascii_case("false")
            || trimmed.eq_ignore_ascii_case("off")
        {
            return None;
        }
        if trimmed != "1"
            && !trimmed.eq_ignore_ascii_case("true")
            && !trimmed.eq_ignore_ascii_case("on")
        {
            return Some(PathBuf::from(trimmed));
        }
    } else if var("CI").is_some() {
        return None;
    }

    if let Some(xdg) = var("XDG_CACHE_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(xdg).join("smelt/parity-cache"));
    }
    var("HOME")
        .filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join(".cache/smelt/parity-cache"))
}

/// Full `rustc -vV` text of [`nested_rustc`], queried once per process.
fn rustc_version_text() -> &'static [u8] {
    static VERSION: OnceLock<Vec<u8>> = OnceLock::new();
    VERSION.get_or_init(|| {
        Command::new(nested_rustc())
            .arg("-vV")
            .output()
            .map_or_default(|output| output.stdout)
    })
}

/// Full version output of `tool` (`node --version` or `python3 --version`),
/// queried once per tool per process.
fn runtime_version_text(tool: &str) -> String {
    static NODE_VER: OnceLock<String> = OnceLock::new();
    static PYTHON_VER: OnceLock<String> = OnceLock::new();
    let probe = |cmd: &str| {
        Command::new(cmd)
            .arg("--version")
            .output()
            .map_or_default(|output| {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                )
            })
    };
    match tool {
        "node" => NODE_VER.get_or_init(|| probe("node")).clone(),
        "python3" => PYTHON_VER.get_or_init(|| probe("python3")).clone(),
        other => probe(other),
    }
}

/// A relative file path paired with its raw bytes.
type FileEntry = (String, Vec<u8>);

/// Relative file paths paired with their raw bytes.
type FileBytes = Vec<FileEntry>;

/// Metadata for a cached file used during LRU budget pruning: `(mtime_nanos, size, path)`.
type CacheEntryMeta = (u128, u64, PathBuf);

/// Inputs identifying a Node or Python oracle check for caching.
#[non_exhaustive]
pub(crate) struct OracleKeyInput<'a> {
    /// Runtime executable name (`"node"` or `"python3"`).
    pub(crate) tool: &'a str,
    /// Time zone (`TZ`) under which the oracle runs.
    pub(crate) zone: &'a str,
    /// Entry file name passed to the runtime.
    pub(crate) entry: &'a str,
    /// Fixture `(relative_path, source_text)` pairs.
    pub(crate) files: &'a [(&'a str, &'a str)],
    /// Expected standard output checked against the oracle.
    pub(crate) expected_stdout: &'a str,
}

/// Computes the content-addressed key for a generated-crate run, or `None` when
/// its files or the compiler cannot be read.
fn crate_cache_key(input: &CrateRunKeyInput<'_>) -> Option<Key> {
    if rustc_version_text().is_empty() {
        return None;
    }
    let crate_files =
        collect_files_recursive(input.crate_dir, &["target", SPECIALIZATION_RECORDS]).ok()?;
    let project_files =
        collect_files_recursive(input.project_root, &["dist", SPECIALIZATION_RECORDS]).ok()?;
    if crate_files.is_empty() || project_files.is_empty() {
        return None;
    }
    let tz_explicit = input.env.iter().any(|(key, _)| *key == "TZ");
    let project_root_str = input.project_root.to_str()?;
    let (normalized_crate_files, crate_is_pure) =
        normalize_crate_files(crate_files, project_root_str, tz_explicit)?;
    Some(Key {
        hash: hash_crate_key(input, &normalized_crate_files, &project_files)?,
        repeatable: crate_is_pure && !project_files_are_impure(&project_files),
    })
}

/// Returns whether any project source file indicates non-determinism or
/// external I/O. A `package.json` that names dependencies does too: what npm
/// installs for them is not in the project. One without (`{"type":"module"}`)
/// is an input like any other.
fn project_files_are_impure(project_files: &[FileEntry]) -> bool {
    project_files.iter().any(|(rel, bytes)| {
        let text = String::from_utf8_lossy(bytes);
        let is_package = rel == "package.json" || rel.ends_with("/package.json");
        (is_package && text.contains("ependencies")) || source_contains_impure_token(&text)
    })
}

/// The generated crate files with their provenance comments normalized, and
/// whether the program is pure. `None` for a source that is not UTF-8.
fn normalize_crate_files(
    crate_files: FileBytes,
    project_root_str: &str,
    tz_explicit: bool,
) -> Option<(FileBytes, bool)> {
    let mut normalized: FileBytes = Vec::with_capacity(crate_files.len());
    let mut is_pure = true;
    for (rel, bytes) in crate_files {
        if rel == "Cargo.toml" {
            let text = std::str::from_utf8(&bytes).ok()?;
            is_pure &= !cargo_toml_has_impure_dep(text);
            normalized.push((rel, bytes));
        } else if Path::new(&rel)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        {
            let text = std::str::from_utf8(&bytes).ok()?;
            let (clean, is_file_pure) =
                normalize_and_check_rust(text, project_root_str, tz_explicit);
            is_pure &= is_file_pure;
            normalized.push((rel, clean.into_bytes()));
        } else {
            normalized.push((rel, bytes));
        }
    }
    Some((normalized, is_pure))
}

/// Computes the SHA-256 hex digest over all crate-run inputs and files.
fn hash_crate_key(
    input: &CrateRunKeyInput<'_>,
    normalized_crate_files: &[FileEntry],
    project_files: &[FileEntry],
) -> Option<String> {
    let mut hasher = Sha256::new();
    hash_len_prefixed(&mut hasher, CRATE_CACHE_SCHEMA.as_bytes());
    hash_len_prefixed(&mut hasher, rustc_version_text());
    hash_len_prefixed(&mut hasher, input.profile.as_bytes());
    hash_len_prefixed(&mut hasher, input.comparison_mode.as_bytes());

    for var in BUILD_ENV_VARS {
        hash_len_prefixed(&mut hasher, var.as_bytes());
        let val = GENERATED_PROFILE
            .iter()
            .find(|(name, _)| name == var)
            .map(|(_, value)| (*value).to_owned())
            .or_else(|| env::var_os(var).map(|value| value.to_string_lossy().into_owned()))
            .unwrap_or_default();
        hash_len_prefixed(&mut hasher, val.as_bytes());
    }

    hash_u64(&mut hasher, u64::try_from(input.args.len()).ok()?);
    for arg in input.args {
        hash_len_prefixed(&mut hasher, arg.as_bytes());
    }
    hash_len_prefixed(&mut hasher, input.stdin);

    let mut sorted_env: Vec<(&str, &str)> = input.env.to_vec();
    sorted_env.sort_unstable();
    hash_u64(&mut hasher, u64::try_from(sorted_env.len()).ok()?);
    for (key, value) in sorted_env {
        hash_len_prefixed(&mut hasher, key.as_bytes());
        hash_len_prefixed(&mut hasher, value.as_bytes());
    }

    let mut sorted_unset: Vec<&str> = input.unset.to_vec();
    sorted_unset.sort_unstable();
    hash_u64(&mut hasher, u64::try_from(sorted_unset.len()).ok()?);
    for key in sorted_unset {
        hash_len_prefixed(&mut hasher, key.as_bytes());
    }

    hash_len_prefixed(&mut hasher, input.expected.as_bytes());
    hash_file_list(&mut hasher, normalized_crate_files)?;
    hash_file_list(&mut hasher, project_files)?;
    Some(hex::encode(hasher.finalize()))
}

/// The SHA-256 of a sorted list of `(relative_path, bytes)` entries.
fn hash_files(files: &[FileEntry]) -> Option<String> {
    let mut hasher = Sha256::new();
    hash_file_list(&mut hasher, files)?;
    Some(hex::encode(hasher.finalize()))
}

/// Hashes a sorted list of `(relative_path, bytes)` entries.
fn hash_file_list(hasher: &mut Sha256, files: &[FileEntry]) -> Option<()> {
    hash_u64(hasher, u64::try_from(files.len()).ok()?);
    for (rel, bytes) in files {
        hash_len_prefixed(hasher, rel.as_bytes());
        hash_len_prefixed(hasher, bytes);
    }
    Some(())
}

/// Computes the content-addressed key for a Node or Python oracle check run by
/// `tool_version`, or `None` without a version or a source.
fn oracle_cache_key(input: &OracleKeyInput<'_>, tool_version: &str) -> Option<Key> {
    if tool_version.is_empty() || input.files.is_empty() {
        return None;
    }
    let mut sorted_files: Vec<(&str, &str)> = input.files.to_vec();
    sorted_files.sort_unstable_by_key(|(name, _)| *name);
    let repeatable = !sorted_files.iter().any(|(name, source)| {
        *name == "package.json"
            || name.ends_with("/package.json")
            || source_contains_impure_token(source)
    });

    let mut hasher = Sha256::new();
    hash_len_prefixed(&mut hasher, ORACLE_CACHE_SCHEMA.as_bytes());
    hash_len_prefixed(&mut hasher, input.tool.as_bytes());
    hash_len_prefixed(&mut hasher, tool_version.as_bytes());
    hash_len_prefixed(&mut hasher, input.zone.as_bytes());
    hash_len_prefixed(&mut hasher, input.entry.as_bytes());
    hash_u64(&mut hasher, u64::try_from(sorted_files.len()).ok()?);
    for (name, source) in sorted_files {
        hash_len_prefixed(&mut hasher, name.as_bytes());
        hash_len_prefixed(&mut hasher, source.as_bytes());
    }
    hash_len_prefixed(&mut hasher, input.expected_stdout.as_bytes());
    Some(Key {
        hash: hex::encode(hasher.finalize()),
        repeatable,
    })
}

/// Returns whether a source fixture contains any token, Python impure-module
/// import, or current-time `Date` call suggesting external state.
fn source_contains_impure_token(source: &str) -> bool {
    IMPURE_SOURCE_TOKENS
        .iter()
        .any(|token| source.contains(token))
        || contains_impure_python_import(source)
        || contains_impure_date_call(source)
}

/// Returns whether `source` imports any module listed in
/// [`IMPURE_PYTHON_MODULES`] via `import m`, `import a, m as b`, or
/// `from m[.sub] import ...`.
fn contains_impure_python_import(source: &str) -> bool {
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("from ") {
            if let Some(module_spec) = rest.split_whitespace().next() {
                let root = module_spec.split('.').next().unwrap_or("");
                if IMPURE_PYTHON_MODULES.contains(&root) {
                    return true;
                }
            }
        } else if let Some(rest) = trimmed.strip_prefix("import ") {
            let clause = rest.split('#').next().unwrap_or(rest);
            for item in clause.split(',') {
                if let Some(module_spec) = item.split_whitespace().next() {
                    let root = module_spec.split('.').next().unwrap_or("");
                    if IMPURE_PYTHON_MODULES.contains(&root) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Returns whether `source` constructs `new Date` without arguments (including
/// `new Date()`, `new Date( )`, or bare `new Date` without parentheses) or
/// calls `Date(...)` directly without `new` (which returns the current time
/// string in JavaScript).
fn contains_impure_date_call(source: &str) -> bool {
    if contains_bare_or_empty_new_date(source) {
        return true;
    }
    let bytes = source.as_bytes();
    let mut offset: usize = 0;
    while let Some(rel) = source.get(offset..).and_then(|slice| slice.find("Date")) {
        let pos = offset.saturating_add(rel);
        let before = pos.checked_sub(1).and_then(|idx| bytes.get(idx)).copied();
        let preceded_by_ident_or_dot =
            before.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'.');
        let after = source.get(pos.saturating_add(4)..).unwrap_or("");
        let is_call = after.trim_start().starts_with('(');
        if !preceded_by_ident_or_dot && is_call {
            let prefix = source.get(..pos).unwrap_or("").trim_end();
            let is_new_date = prefix.ends_with("new")
                && prefix
                    .len()
                    .checked_sub(3)
                    .and_then(|idx| idx.checked_sub(1))
                    .and_then(|idx| bytes.get(idx))
                    .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || *ch == b'_'));
            if !is_new_date {
                return true;
            }
        }
        offset = pos.saturating_add(4);
    }
    false
}

/// Returns whether `source` has `new Date` with no arguments (`new Date()`,
/// `new Date( )`, or `new Date` not followed by `(`).
fn contains_bare_or_empty_new_date(source: &str) -> bool {
    let mut rest = source;
    while let Some((_, after)) = rest.split_once("new Date") {
        let next_ident = after
            .as_bytes()
            .first()
            .is_some_and(|ch| ch.is_ascii_alphanumeric() || *ch == b'_');
        if !next_ident {
            let trimmed = after.trim_start();
            match trimmed.strip_prefix('(') {
                None => return true,
                Some(inside) if inside.trim_start().starts_with(')') => return true,
                Some(_) => {}
            }
        }
        rest = after;
    }
    false
}

/// Returns whether a generated `Cargo.toml` declares any impure dependency.
fn cargo_toml_has_impure_dep(manifest: &str) -> bool {
    let mut in_deps = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_deps = trimmed.starts_with("[dependencies")
                || trimmed.starts_with("[dev-dependencies")
                || trimmed.starts_with("[build-dependencies");
            continue;
        }
        if !in_deps || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, _)) = trimmed.split_once('=') {
            let dep = key.trim();
            if IMPURE_CARGO_DEPS.contains(&dep) {
                return true;
            }
        }
    }
    false
}

/// Redacts the project's folder, so identical programs in different temporary
/// directories share one hash, and says whether the generated Rust performs no
/// unkeyed external I/O.
fn normalize_and_check_rust(source: &str, project_root: &str, tz_explicit: bool) -> (String, bool) {
    let mut out = String::with_capacity(source.len());
    let mut is_pure = true;
    let mut mentions = source.match_indices(project_root).peekable();
    let mut end = 0_usize;
    for whole_line in source.split_inclusive('\n') {
        end = end.saturating_add(whole_line.len());
        let line = whole_line.lines().next().unwrap_or_default();
        let mut names_project = false;
        while mentions.next_if(|(at, _)| *at < end).is_some() {
            names_project = !project_root.is_empty();
        }
        // Any non-comment reference to the temporary project directory means
        // the generated program embeds a scratch path and may access disk.
        if (names_project || rust_line_is_impure(line, tz_explicit))
            && !line.trim().starts_with("// source: ")
        {
            is_pure = false;
        }
        if names_project {
            out.push_str(&line.replace(project_root, "<project>"));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    (out, is_pure)
}

/// Checks a single line of generated Rust for unkeyed host I/O, clock reads or
/// randomness.
///
/// The emitted runtime prelude inlines a few helper definitions into most pure
/// programs (`smelt_blob_record` / `SmeltBlob::with_metadata`, `clock.rs`,
/// `reflection.rs`'s `Date` fallback, `smelt_date_zone_id`, and `py_print`'s
/// 1 ms flush timer). Those exact prelude helper lines are allowed here while
/// the source purity gate rejects every program that actually calls `Date.now`,
/// `new Date()`, `Date()`, `performance.now`, `time`, `datetime`, `File`, etc.
/// Any `SystemTime::now` or `Instant::now` outside those fixed prelude lines
/// marks the crate uncacheable.
fn rust_line_is_impure(line: &str, tz_explicit: bool) -> bool {
    // Each name below has one of these in it, and few lines do.
    if !line.contains(':')
        || !["std::", "rand", "::now"]
            .iter()
            .any(|part| line.contains(part))
    {
        return false;
    }
    if line.contains("std::net::")
        || line.contains("std::process::Command")
        || line.contains("std::io::stdin")
        || line.contains("std::env::args")
        || line.contains("std::env::vars")
        || line.contains("std::env::current_dir")
        || line.contains("getrandom::")
        || line.contains("rand::")
    {
        return true;
    }

    let is_tz_zone_helper = tz_explicit
        && line.contains("fn smelt_date_zone_id()")
        && line.contains("::std::env::var(\"TZ\")");
    let is_py_unbuffered = line.contains("::std::env::var_os(\"PYTHONUNBUFFERED\")");
    let is_prelude_system_time = line.contains("smelt_blob_record(")
        || line.contains("Self::file_from_bytes(")
        || line.contains("SMELT_DATE_NOW.with(")
        || line.contains("SmeltDate::new(::std::time::SystemTime::now()");
    let is_prelude_instant = line.contains("let time = ::std::time::Instant::now();")
        || line.contains("let now = ::std::time::Instant::now();");

    if line.contains("SystemTime::now") && !is_prelude_system_time {
        return true;
    }
    if line.contains("Instant::now") && !is_prelude_instant {
        return true;
    }
    if line.contains("std::fs::") && !is_tz_zone_helper {
        return true;
    }
    if (line.contains("std::env::var(") || line.contains("std::env::var_os("))
        && !is_tz_zone_helper
        && !is_py_unbuffered
    {
        return true;
    }
    false
}

/// Recursively collects `(normalized_rel_path, bytes)` under `root`, skipping
/// `skip_top_dirs` at the top level and sorting deterministically by path.
fn collect_files_recursive(root: &Path, skip_top_dirs: &[&str]) -> io::Result<FileBytes> {
    let mut files = Vec::new();
    collect_dir(root, root, skip_top_dirs, &mut files)?;
    files.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

/// Helper for [`collect_files_recursive`].
fn collect_dir(
    root: &Path,
    dir: &Path,
    skip_top_dirs: &[&str],
    out: &mut FileBytes,
) -> io::Result<()> {
    for raw_entry in fs::read_dir(dir)? {
        let entry = raw_entry?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .to_string_lossy()
            .replace('\\', "/");
        if skip_top_dirs.contains(&rel.as_str()) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_dir(root, &path, &[], out)?;
        } else if file_type.is_file() {
            out.push((rel, fs::read(&path)?));
        }
    }
    Ok(())
}

/// Feeds a little-endian `u64` into `hasher`.
fn hash_u64(hasher: &mut Sha256, value: u64) {
    hasher.update(value.to_le_bytes());
}

/// Feeds length-prefixed bytes into `hasher` so adjacent fields cannot collide.
fn hash_len_prefixed(hasher: &mut Sha256, bytes: &[u8]) {
    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    hash_u64(hasher, len);
    hasher.update(bytes);
}

/// Two-character sharded cache path `<root>/<bucket>/<aa>/<key>.ok`.
fn entry_path(root: &Path, bucket: &str, key: &str) -> PathBuf {
    let shard = key.get(..2).unwrap_or("00");
    root.join(bucket).join(shard).join(format!("{key}.ok"))
}

/// Writes `bytes` to `path` atomically via a unique sibling temp file and rename.
fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let Some(parent) = path.parent() else {
        return Err(io::Error::other("cache path has no parent directory"));
    };
    fs::create_dir_all(parent)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp, bytes)?;
    if let Err(error) = fs::rename(&tmp, path) {
        drop(fs::remove_file(&tmp));
        return Err(error);
    }
    Ok(())
}

/// Best-effort mtime refresh so size eviction behaves as LRU.
fn touch_mtime(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        drop(file.set_modified(SystemTime::now()));
    }
}

/// Configured cache size budget in bytes.
fn max_cache_bytes() -> u64 {
    let mb = env::var("SMELT_PARITY_CACHE_MAX_MB")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_MAX_CACHE_MB);
    mb.saturating_mul(1024_u64.saturating_mul(1024))
}

/// Deletes the oldest cache entries under `root` until total size is within 80%
/// of `max_bytes`.
fn prune_to_budget(root: &Path, max_bytes: u64) -> io::Result<()> {
    // Every edit adds pieces and none tells which are old. Main's list stays.
    let pieces = root.join("passed.pieces");
    if fs::metadata(&pieces).is_ok_and(|file| file.len() > MAX_PIECES_BYTES) {
        fs::remove_file(pieces)?;
    }
    let mut entries: Vec<CacheEntryMeta> = Vec::new();
    let mut total: u64 = 0;
    for bucket in [
        CheckKind::Crate.bucket(),
        CheckKind::Oracle.bucket(),
        UNREPEATABLE,
        EVALUATED,
    ] {
        let bucket_dir = root.join(bucket);
        if !bucket_dir.is_dir() {
            continue;
        }
        collect_cache_entries(&bucket_dir, &mut entries, &mut total)?;
    }
    if total <= max_bytes {
        return Ok(());
    }
    let target = max_bytes.saturating_mul(4).checked_div(5).unwrap_or(0);
    entries.sort_unstable_by_key(|(mtime, _, _)| *mtime);
    for (_, size, path) in entries {
        if total <= target {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
    Ok(())
}

/// Walks a cache bucket directory, collecting `(mtime_nanos, size, path)`.
fn collect_cache_entries(
    dir: &Path,
    out: &mut Vec<CacheEntryMeta>,
    total: &mut u64,
) -> io::Result<()> {
    for raw_entry in fs::read_dir(dir)? {
        let Ok(entry) = raw_entry else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            drop(collect_cache_entries(&path, out, total));
        } else if meta.is_file() {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |dur| dur.as_nanos());
            let size = meta.len();
            *total = total.saturating_add(size);
            out.push((mtime, size, path));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{
        CachedCrateCheck, TempProject, ensure, ensure_eq, verify_generated_crate_stdout_in,
    };
    use super::*;

    /// Builds a minimal pure project + generated crate under a fresh temp dir.
    fn write_pure_fixture(root: &Path, main_rs: &str, cargo_toml: &str) -> io::Result<()> {
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("src/main.ts"), "console.log(1 + 2);\n")?;
        fs::write(root.join("Smelt.toml"), "[project]\nname = \"p\"\n")?;
        fs::create_dir_all(root.join("dist/src"))?;
        fs::write(root.join("dist/Cargo.toml"), cargo_toml)?;
        fs::write(root.join("dist/src/main.rs"), main_rs)?;
        Ok(())
    }

    /// The key a run of this crate may be skipped by, if there is one.
    fn test_key(root: &Path, tz: &str, mode: &str) -> Option<String> {
        crate_cache_key(&CrateRunKeyInput {
            crate_dir: &root.join("dist"),
            project_root: root,
            profile: "dev",
            comparison_mode: mode,
            args: &[],
            stdin: &[],
            env: &[("TZ", tz)],
            unset: &[],
            expected: "3\n",
        })
        .filter(|key| key.repeatable)
        .map(|key| key.hash)
    }

    #[test]
    fn crate_key_changes_on_code_feature_env_and_redacts_source_comment() -> TestResult {
        let p1 = TempProject::new()?;
        let p2 = TempProject::new()?;
        let cargo_a = "[package]\nname = \"p\"\n[dependencies]\nserde = \"1\"\n";
        let cargo_b = "[package]\nname = \"p\"\n[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n";
        let rs_a1 = format!(
            "// source: {}/src/main.ts\nfn main() {{ println!(\"3\"); }}\n",
            p1.path().display()
        );
        let rs_a2 = format!(
            "// source: {}/src/main.ts\nfn main() {{ println!(\"3\"); }}\n",
            p2.path().display()
        );
        write_pure_fixture(p1.path(), &rs_a1, cargo_a)?;
        write_pure_fixture(p2.path(), &rs_a2, cargo_a)?;
        // What evaluating a class leaves in the crate names the project's folder.
        for project in [&p1, &p2] {
            for folder in ["dist/.smelt/specialization", ".smelt/specialization-cache"] {
                let records = project.path().join(folder);
                fs::create_dir_all(&records)?;
                fs::write(records.join("k.json"), project.path().display().to_string())?;
            }
        }

        let k1 = test_key(p1.path(), "UTC", "node-parity-zone");
        let k2 = test_key(p2.path(), "UTC", "node-parity-zone");
        ensure(k1.is_some(), "pure fixture must be cacheable")?;
        ensure_eq(&k1, &k2, "provenance comment redaction must share one key")?;
        ensure(
            k1 != test_key(p1.path(), "America/New_York", "node-parity-zone"),
            "TZ change must miss",
        )?;
        ensure(
            k1 != test_key(p1.path(), "UTC", "python-parity-dev"),
            "mode change must miss",
        )?;

        fs::write(
            p1.path().join("dist/src/main.rs"),
            "fn main() { println!(\"4\"); }\n",
        )?;
        ensure(
            k1 != test_key(p1.path(), "UTC", "node-parity-zone"),
            "emitted code change must miss",
        )?;

        fs::write(p1.path().join("dist/src/main.rs"), &rs_a1)?;
        fs::write(p1.path().join("dist/Cargo.toml"), cargo_b)?;
        ensure(
            k1 != test_key(p1.path(), "UTC", "node-parity-zone"),
            "dependency feature change must miss",
        )?;

        fs::write(p1.path().join("dist/Cargo.toml"), cargo_a)?;
        fs::create_dir(p1.path().join("dist/.cargo"))?;
        fs::write(p1.path().join("dist/.cargo/config.toml"), "[build]\n")?;
        ensure(
            k1 != test_key(p1.path(), "UTC", "node-parity-zone"),
            "a change of the build flags must miss",
        )
    }

    /// The folder a build of a project with `source` keeps its evaluations in.
    fn shared_folder(stores: &ParityStores, source: &str) -> TestResult<Option<PathBuf>> {
        let project = TempProject::new()?;
        write_pure_fixture(project.path(), "", "")?;
        fs::write(project.path().join("src/main.py"), source)?;
        stores.share_evaluations(project.path())?;
        let link = project
            .path()
            .join(SPECIALIZATION_RECORDS)
            .join("specialization-cache");
        Ok(fs::read_link(link).ok())
    }

    #[test]
    fn projects_of_one_text_share_their_evaluations() -> TestResult {
        let cache = TempProject::new()?;
        let stores = stores_from(&[("SMELT_PARITY_CACHE", cache.path())]);
        let first = shared_folder(&stores, "class A:\n    x = 1\n")?;
        ensure(first.is_some(), "a repeatable project must have a folder")?;
        ensure_eq(
            &first,
            &shared_folder(&stores, "class A:\n    x = 1\n")?,
            "the same text must find what the first build left",
        )?;
        ensure(
            first != shared_folder(&stores, "class A:\n    x = 2\n")?,
            "another text must not",
        )?;
        ensure_eq(
            &shared_folder(&stores, "import time\nclass A:\n    x = time.time()\n")?,
            &None,
            "a program that reads the clock must be evaluated each time",
        )?;
        ensure_eq(
            &shared_folder(&ParityStores::default(), "class A:\n    x = 1\n")?,
            &None,
            "without the local cache nothing is shared",
        )
    }

    #[test]
    fn impure_programs_are_never_cached() -> TestResult {
        let p = TempProject::new()?;
        let base_cargo = "[package]\nname = \"p\"\n[dependencies]\n";
        write_pure_fixture(p.path(), "fn main() {}\n", base_cargo)?;

        fs::write(
            p.path().join("src/main.ts"),
            "console.log(Math.random());\n",
        )?;
        ensure(
            test_key(p.path(), "UTC", "node-parity-zone").is_none(),
            "Math.random must not be cached",
        )?;

        fs::write(p.path().join("src/main.ts"), "console.log(1);\n")?;
        fs::write(
            p.path().join("dist/src/main.rs"),
            "fn main() { let _ = std::fs::read(\"x\"); }\n",
        )?;
        ensure(
            test_key(p.path(), "UTC", "node-parity-zone").is_none(),
            "std::fs must not be cached",
        )?;

        fs::write(
            p.path().join("dist/src/main.rs"),
            format!("fn main() {{ let _ = \"{}\"; }}\n", p.path().display()),
        )?;
        ensure(
            test_key(p.path(), "UTC", "node-parity-zone").is_none(),
            "embedded temp path must not be cached",
        )?;

        fs::write(p.path().join("dist/src/main.rs"), "fn main() {}\n")?;
        fs::write(
            p.path().join("dist/Cargo.toml"),
            "[package]\nname = \"p\"\n[dependencies]\nrand = \"0.9\"\n",
        )?;
        ensure(
            test_key(p.path(), "UTC", "node-parity-zone").is_none(),
            "rand dep must not be cached",
        )?;

        // User-code SystemTime::now / Instant::now outside prelude helpers.
        fs::write(p.path().join("dist/Cargo.toml"), base_cargo)?;
        fs::write(
            p.path().join("dist/src/main.rs"),
            "fn main() { let _ = std::time::SystemTime::now(); }\n",
        )?;
        ensure(
            test_key(p.path(), "UTC", "node-parity-zone").is_none(),
            "SystemTime::now outside prelude must not be cached",
        )?;
        fs::write(
            p.path().join("dist/src/main.rs"),
            "fn main() { let _ = std::time::Instant::now(); }\n",
        )?;
        ensure(
            test_key(p.path(), "UTC", "node-parity-zone").is_none(),
            "Instant::now outside prelude must not be cached",
        )
    }

    #[test]
    fn a_package_json_is_cached_only_without_dependencies() -> TestResult {
        let p = TempProject::new()?;
        write_pure_fixture(
            p.path(),
            "fn main() {}\n",
            "[package]\nname=\"test\"\n[dependencies]\n",
        )?;
        for (package, cacheable) in [
            (r#"{"type":"module"}"#, true),
            (r#"{"dependencies":{"left-pad":"1"}}"#, false),
            (r#"{"devDependencies":{"left-pad":"1"}}"#, false),
        ] {
            fs::write(p.path().join("package.json"), package)?;
            ensure(
                test_key(p.path(), "UTC", "stdout").is_some() == cacheable,
                format!("a project whose package.json is {package}"),
            )?;
        }
        Ok(())
    }

    #[test]
    fn oracle_purity_rejects_python_imports_and_ts_clock_crypto() -> TestResult {
        let impure_cases = [
            "from os import environ\nprint(environ)\n",
            "from sys import stdin\nprint(stdin.read())\n",
            "x = input()\nprint(x)\n",
            "from secrets import token_hex\nprint(token_hex(4))\n",
            "import time as t\nprint(t.time())\n",
            "import math, random\nprint(random.random())\n",
            "const d = new Date;\nconsole.log(d);\n",
            "console.log(Date());\n",
            "console.log(crypto.randomUUID());\n",
            "console.time('a'); console.timeEnd('a');\n",
            "console.log(Temporal.Now.instant());\n",
        ];
        for source in impure_cases {
            ensure(
                source_contains_impure_token(source),
                format!("must reject impure source: {source:?}"),
            )?;
        }
        // Fixed-timestamp Date construction stays pure.
        ensure(
            !source_contains_impure_token(
                "const d = new Date(0); const e = new Date('2020-01-01');\n",
            ),
            "fixed-timestamp new Date(...) must stay pure",
        )
    }

    #[test]
    fn failing_run_is_never_stored_in_cache() -> TestResult {
        let project = TempProject::new()?;
        let cache = TempProject::new()?;
        write_pure_fixture(
            project.path(),
            "fn main() { println!(\"ok\"); }\n",
            "[package]\nname = \"p\"\n[dependencies]\n",
        )?;
        let check = CachedCrateCheck {
            project_root: project.path(),
            profile: "dev",
            comparison_mode: "node-parity-zone",
            env: &[("TZ", "UTC")],
            unset: &[],
            expected: "right\n",
            mismatch_label: "test mismatch",
        };
        let stores = ParityStores {
            cache: Some(cache.path().to_owned()),
            ..ParityStores::default()
        };
        let calls = AtomicUsize::new(0);
        let run_wrong = |_: &Path| {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok("wrong\n".to_owned())
        };
        let first = verify_generated_crate_stdout_in(&stores, &check, run_wrong);
        ensure(first.is_err(), "first failing run must return Err")?;
        let second = verify_generated_crate_stdout_in(&stores, &check, run_wrong);
        ensure(second.is_err(), "second failing run must return Err")?;
        ensure_eq(
            &calls.load(Ordering::Relaxed),
            &2,
            "failing run must never be cached; closure must run both times",
        )?;

        let run_right = |_: &Path| {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok("right\n".to_owned())
        };
        verify_generated_crate_stdout_in(&stores, &check, run_right)?;
        verify_generated_crate_stdout_in(&stores, &check, run_right)?;
        ensure_eq(
            &calls.load(Ordering::Relaxed),
            &3,
            "passing run must be stored once comparison succeeds and served on repeat",
        )
    }

    /// Stores resolved from exactly the variables in `vars`.
    fn stores_from(vars: &[(&str, &Path)]) -> ParityStores {
        ParityStores::from_vars(|name| {
            vars.iter()
                .find(|(var, _)| *var == name)
                .map(|(_, value)| value.to_string_lossy().into_owned())
        })
    }

    /// Checks the crate of `project` against `expected` with a run that prints
    /// `3`; returns whether it passed and whether the run happened.
    fn checked(stores: &ParityStores, project: &Path, expected: &str) -> (bool, bool) {
        let check = CachedCrateCheck {
            project_root: project,
            profile: "dev",
            comparison_mode: "node-parity-zone",
            env: &[("TZ", "UTC")],
            unset: &[],
            expected,
            mismatch_label: "test mismatch",
        };
        let mut ran = false;
        let result = verify_generated_crate_stdout_in(stores, &check, |_| {
            ran = true;
            Ok("3\n".to_owned())
        });
        (result.is_ok(), ran)
    }

    /// A pure fixture and the manifest its passing run writes under `CI`.
    fn recorded_manifest(project: &Path) -> TestResult<PathBuf> {
        write_pure_fixture(
            project,
            "fn main() { println!(\"3\"); }\n",
            "[package]\nname = \"p\"\n[dependencies]\n",
        )?;
        let manifest = project.with_extension("manifest");
        let writer = stores_from(&[
            ("CI", Path::new("true")),
            ("SMELT_PARITY_MANIFEST_WRITE", &manifest),
        ]);
        ensure_eq(
            &checked(&writer, project, "3\n"),
            &(true, true),
            "recording must run the check",
        )?;
        ensure_eq(
            &checked(&writer, project, "3\n"),
            &(true, true),
            "a writer must not skip what it recorded itself",
        )?;
        Ok(manifest)
    }

    /// With `SMELT_PARITY_KNOWN_ONLY` a program that has not passed is an error and
    /// does not run, with a key or without one; one that has passed is still one.
    #[test]
    fn known_only_never_runs_a_program() -> TestResult {
        let project = TempProject::new()?;
        let manifest = recorded_manifest(project.path())?;
        let stores = stores_from(&[
            ("SMELT_PARITY_CACHE", Path::new("0")),
            ("SMELT_PARITY_MANIFEST_READ", &manifest),
            ("SMELT_PARITY_KNOWN_ONLY", Path::new("1")),
        ]);
        let passed = checked(&stores, project.path(), "3\n");
        fs::write(project.path().join("dist/src/main.rs"), "fn main() {}\n")?;
        let changed = checked(&stores, project.path(), "3\n");
        fs::write(project.path().join("src/main.ts"), "Math.random();\n")?;
        let impure = checked(&stores, project.path(), "3\n");
        fs::remove_file(&manifest)?;
        ensure_eq(
            &[passed, changed, impure],
            &[(true, false), (false, false), (false, false)],
            "(passed, ran) of a recorded, a changed and an impure program",
        )
    }

    /// A listing names each unknown program with its new pieces and lets the test go
    /// on, so a program after a changed one is looked at too.
    #[test]
    fn a_listing_has_the_new_pieces_of_every_program() -> TestResult {
        let project = TempProject::new()?;
        let manifest = recorded_manifest(project.path())?;
        let list = project.path().with_extension("new");
        let stores = stores_from(&[
            ("SMELT_PARITY_CACHE", Path::new("0")),
            ("SMELT_PARITY_MANIFEST_READ", &manifest),
            ("SMELT_PARITY_KNOWN_ONLY", Path::new("1")),
            ("SMELT_PARITY_NEW_PIECES", &list),
        ]);
        for text in ["3", "4"] {
            fs::write(
                project.path().join("dist/src/main.rs"),
                format!("fn main() {{ println!(\"{text}\"); }}\n"),
            )?;
            ensure_eq(
                &checked(&stores, project.path(), "3\n"),
                &(true, false),
                "a listing goes on and runs nothing",
            )?;
        }
        fs::write(project.path().join("dist/src/main.rs"), "fn main() {\n}\n")?;
        ensure_eq(
            &checked(&stores, project.path(), "3\n"),
            &(true, false),
            "a listing goes on and runs nothing",
        )?;
        let listed = fs::read_to_string(&list)?;
        fs::remove_file(&list)?;
        fs::remove_file(manifest.with_extension("pieces"))?;
        fs::remove_file(&manifest)?;
        let new: Vec<usize> = listed
            .lines()
            .map(|line| line.split(' ').count().saturating_sub(1))
            .collect();
        // A text the source does not have is the compiler's choice, so a new piece. Two
        // new lines are too, and that the one follows the other.
        ensure_eq(&new, &vec![1, 3], &listed)
    }

    /// A program that is not repeatable runs every time, also after it passed; that
    /// pass only says that its text did not change since.
    #[test]
    fn an_impure_pass_is_remembered_but_never_skips_a_run() -> TestResult {
        let project = TempProject::new()?;
        let cache = TempProject::new()?;
        write_pure_fixture(
            project.path(),
            "fn main() {}\n",
            "[package]\nname = \"p\"\n",
        )?;
        fs::write(project.path().join("src/main.ts"), "Math.random();\n")?;
        let stores = |known_only| ParityStores {
            cache: Some(cache.path().to_owned()),
            known_only,
            ..ParityStores::default()
        };
        let steps = [false, false, true]
            .map(|known_only| checked(&stores(known_only), project.path(), "3\n"));
        ensure_eq(
            &steps,
            &[(true, true), (true, true), (true, false)],
            "(passed, ran) of a first run, a second one and a listing",
        )
    }

    /// CI's pass of a program that is not repeatable is in no manifest, so nothing skips
    /// it, but a listing knows its text from the file beside.
    #[test]
    fn a_listing_knows_an_impure_program_ci_ran() -> TestResult {
        let project = TempProject::new()?;
        write_pure_fixture(
            project.path(),
            "fn main() {}\n",
            "[package]\nname = \"p\"\n",
        )?;
        fs::write(project.path().join("src/main.ts"), "Math.random();\n")?;
        let manifest = project.path().with_extension("manifest");
        let list = project.path().with_extension("new");
        let writer = stores_from(&[
            ("CI", Path::new("true")),
            ("SMELT_PARITY_MANIFEST_WRITE", &manifest),
        ]);
        let listing = stores_from(&[
            ("SMELT_PARITY_CACHE", Path::new("0")),
            ("SMELT_PARITY_MANIFEST_READ", &manifest),
            ("SMELT_PARITY_KNOWN_ONLY", Path::new("1")),
            ("SMELT_PARITY_NEW_PIECES", &list),
        ]);
        let steps = [&writer, &listing].map(|stores| checked(stores, project.path(), "3\n"));
        let listed = list.exists();
        let skips = checked(&manifest_reader(&manifest), project.path(), "3\n");
        drop(fs::remove_file(&manifest));
        fs::remove_file(manifest.with_extension("pieces"))?;
        ensure_eq(
            &(steps, listed, skips),
            &([(true, true), (true, false)], false, (true, true)),
            "(passed, ran) of CI's run and a listing, whether it lists it, and a later run",
        )
    }

    /// Stores of a pull request run: `CI` and the manifest, nothing else.
    fn manifest_reader(manifest: &Path) -> ParityStores {
        stores_from(&[
            ("CI", Path::new("true")),
            ("SMELT_PARITY_MANIFEST_READ", manifest),
        ])
    }

    #[test]
    fn manifest_hit_skips_the_run_under_ci() -> TestResult {
        let project = TempProject::new()?;
        let manifest = recorded_manifest(&project.path().join("a"))?;
        let recorded = fs::read_to_string(&manifest)?;
        ensure_eq(
            &read_manifest(&manifest).len(),
            &1,
            "one key, however often the check ran",
        )?;

        let reader = manifest_reader(&manifest);
        ensure(
            reader.cache.is_none(),
            "the mutable cache must stay off under CI",
        )?;
        ensure_eq(
            &checked(&reader, &project.path().join("a"), "3\n"),
            &(true, false),
            "a listed check must be skipped",
        )?;
        let stats = reader.stats.lock().map_err(|error| error.to_string())?;
        ensure_eq(&stats.crates.hits, &1, "the skip must be counted")?;
        drop(stats);

        // Other text at the same place misses, runs, and leaves no trace.
        fs::write(
            project.path().join("a/dist/src/main.rs"),
            "fn main() { println!(\"4\"); }\n",
        )?;
        ensure_eq(
            &checked(&reader, &project.path().join("a"), "3\n"),
            &(true, true),
            "changed emitted code must run",
        )?;
        ensure_eq(
            &fs::read_to_string(&manifest)?,
            &recorded,
            "reading must never write the manifest",
        )
    }

    #[test]
    fn manifest_miss_runs_the_check() -> TestResult {
        let temp = TempProject::new()?;
        let project = temp.path().join("a");
        let manifest = recorded_manifest(&project)?;
        let recorded = fs::read_to_string(&manifest)?;
        ensure_eq(
            &checked(&manifest_reader(&manifest), &project, "4\n"),
            &(false, true),
            "a changed expected output must run and fail",
        )?;

        let (header, keys) = recorded.split_once('\n').ok_or("no header")?;
        let other_rustc = manifest_header(b"rustc 0.0.0");
        ensure(header != other_rustc, "the header must name the compiler")?;
        let unusable = [
            format!("{other_rustc}\n{keys}"),
            recorded.replace(CRATE_CACHE_SCHEMA, "smelt-parity-crate-v0"),
            recorded.replace("harness:", "harness:0"),
            keys.to_owned(),
            format!("{recorded}not-a-key\n"),
            String::new(),
        ];
        for text in unusable {
            fs::write(&manifest, &text)?;
            ensure_eq(
                &checked(&manifest_reader(&manifest), &project, "3\n"),
                &(true, true),
                format!("must run under the manifest {text:?}"),
            )?;
        }
        fs::remove_file(&manifest)?;
        ensure_eq(
            &checked(&manifest_reader(&manifest), &project, "3\n"),
            &(true, true),
            "must run without a manifest",
        )
    }

    #[test]
    fn failing_and_impure_checks_never_reach_the_manifest() -> TestResult {
        let temp = TempProject::new()?;
        let project = temp.path().join("a");
        write_pure_fixture(
            &project,
            "fn main() { println!(\"3\"); }\n",
            "[package]\nname = \"p\"\n[dependencies]\n",
        )?;
        let manifest = temp.path().join("manifest");
        let writer = stores_from(&[
            ("CI", Path::new("true")),
            ("SMELT_PARITY_MANIFEST_WRITE", &manifest),
        ]);
        ensure_eq(
            &checked(&writer, &project, "4\n"),
            &(false, true),
            "the wrong output must fail",
        )?;
        ensure(!manifest.exists(), "a failing check must not be recorded")?;

        fs::write(project.join("src/main.ts"), "console.log(Math.random());\n")?;
        ensure_eq(
            &checked(&writer, &project, "3\n"),
            &(true, true),
            "an impure check must run",
        )?;
        ensure(!manifest.exists(), "an impure check must not be recorded")?;

        append_verified(&manifest, &"0".repeat(64))?;
        let reader = manifest_reader(&manifest);
        ensure_eq(
            &checked(&reader, &project, "3\n"),
            &(true, true),
            "an impure check must run beside a manifest",
        )?;
        let stats = reader.stats.lock().map_err(|error| error.to_string())?;
        ensure_eq(
            &(stats.crates.misses, stats.crates.uncacheable),
            &(0, 1),
            "an impure check must not be looked up",
        )
    }

    /// Writers that share a manifest, one of which starts it, each add whole lines.
    /// Every append opens the file anew, so the lock treats threads as processes.
    #[test]
    fn appends_at_once_keep_every_key_whole() -> TestResult {
        let temp = TempProject::new()?;
        let manifest = temp.path().join("manifest");
        let key = |writer: usize, number: usize| format!("{writer:032x}{number:032x}");
        let write = |writer| (0..100).try_for_each(|n| append_verified(&manifest, &key(writer, n)));
        std::thread::scope(|scope| {
            for writer in 0..8 {
                scope.spawn(move || write(writer));
            }
        });
        let text = fs::read_to_string(&manifest)?;
        let keys = parse_manifest(&text, &manifest_header(rustc_version_text()))?;
        ensure_eq(
            &(text.lines().count(), keys.len()),
            &(801, 800),
            "(lines, different keys) of 8 writers with 100 keys each",
        )?;

        fs::write(&manifest, "another header\n")?;
        ensure(
            append_verified(&manifest, &key(0, 0)).is_err(),
            "keys of this run must not join those of another harness or compiler",
        )
    }

    #[test]
    fn the_stats_file_sums_every_process() -> TestResult {
        let temp = TempProject::new()?;
        let file = temp.path().join("stats");
        for outcome in [Outcome::Hit, Outcome::Miss, Outcome::Hit] {
            let stores = stores_from(&[("SMELT_PARITY_CACHE_STATS_FILE", &file)]);
            stores.count(CheckKind::Crate, outcome);
            stores.count(CheckKind::Oracle, Outcome::Uncacheable);
        }
        ensure_eq(
            &fs::read_to_string(&file)?.as_str(),
            &"[parity-cache] crate: 2 hits, 1 misses, 0 uncacheable | oracle: 0 hits, 0 misses, 3 uncacheable\n",
            "counts must add up over processes",
        )
    }

    #[test]
    fn prune_removes_oldest_entries_when_over_budget() -> TestResult {
        let p = TempProject::new()?;
        let root = p.path();
        let old_path = entry_path(root, "crates", "aa11");
        let new_path = entry_path(root, "crates", "bb22");
        atomic_write(&old_path, &[b'a'; 100])?;
        let older = SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(60))
            .unwrap_or(UNIX_EPOCH);
        fs::OpenOptions::new()
            .write(true)
            .open(&old_path)?
            .set_modified(older)?;
        atomic_write(&new_path, &[b'b'; 100])?;

        let pieces = root.join("passed.pieces");
        let list = fs::File::create(&pieces)?;
        list.set_len(MAX_PIECES_BYTES)?;
        prune_to_budget(root, 150)?;
        ensure(pieces.exists(), "a list within its limit must remain")?;
        list.set_len(MAX_PIECES_BYTES.saturating_add(1))?;
        prune_to_budget(root, 150)?;
        ensure(!pieces.exists(), "a list over its limit must go")?;
        ensure(!old_path.exists(), "oldest entry must be evicted")?;
        ensure(new_path.exists(), "newest entry must remain")
    }
}
