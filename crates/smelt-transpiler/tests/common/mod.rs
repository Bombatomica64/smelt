//! Shared integration-test helpers for `smelt-transpiler`.

#![allow(
    dead_code,
    reason = "shared CLI test helpers are used by different test shards"
)]
// `redundant_pub_crate` and rustc's `unreachable_pub` are mutually unsatisfiable
// here: this module is `mod common;`-included into several integration-test
// binaries, so `pub(crate)` reads as redundant to clippy while plain `pub` reads
// as unreachable to rustc. `pub(crate)` is the more accurate of the two -- the
// test binary really is the crate these helpers belong to -- so the clippy side
// is the one suppressed.
#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) is correct for a helper module shared across test binaries; plain pub trips unreachable_pub instead"
)]

use std::{
    error::Error,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use sha2::{Digest as _, Sha256};
use smelt_specialize::prereq::{locate_executable, missing_prerequisite};

pub(crate) mod parity_cache;
mod run_records;
pub(crate) mod smelt_bin;
mod smelt_server;

/// Result type used by integration tests.
pub(crate) type TestResult<T = ()> = Result<T, Box<dyn Error>>;

/// Whether `test` must stop because one of `tools` is not on `PATH`.
///
/// The missing tool goes through [`missing_prerequisite`], so `Ok(true)` is a
/// reported skip and strict mode makes it an error instead.
pub(crate) fn tool_missing(test: &str, tools: &[&str]) -> TestResult<bool> {
    let Some(tool) = tools
        .iter()
        .find(|tool| locate_executable(tool, &[]).is_none())
    else {
        return Ok(false);
    };
    missing_prerequisite::<Box<dyn Error>>(test, tool)?;
    Ok(true)
}

/// Returns the workspace root for the integration tests.
pub(crate) fn workspace_root() -> Result<&'static Path, io::Error> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "workspace root"))
}

/// Runs the `smelt` binary from the workspace root and returns stdout.
pub(crate) fn smelt(args: &[&str]) -> TestResult<String> {
    smelt_in(workspace_root()?, args)
}

/// Runs the `smelt` binary from `dir` and returns stdout.
///
/// The companion of [`smelt`], which always runs from the workspace root. A
/// manifest path is resolved against the process's working directory, and
/// everything INSIDE the manifest is resolved against the manifest's own
/// directory — so a test that wants to prove the two are not confused has to
/// choose the working directory itself.
pub(crate) fn smelt_in(dir: &Path, args: &[&str]) -> TestResult<String> {
    let built = match args {
        ["build"] => Some(dir.to_path_buf()),
        ["--manifest-path", manifest, "build"] => {
            dir.join(manifest).parent().map(Path::to_path_buf)
        }
        _ => None,
    };
    if let Some(project) = built {
        parity_cache::stores().share_evaluations(&project)?;
    }
    let ran = smelt_server::run(smelt_bin::smelt_bin()?, dir, args)?;
    if !ran.success {
        return Err(io::Error::other(format!(
            "smelt failed\nstdout:\n{}\nstderr:\n{}",
            ran.stdout, ran.stderr
        ))
        .into());
    }
    Ok(ran.stdout)
}

/// Temporary project directory used by integration tests.
pub(crate) struct TempProject {
    path: PathBuf,
}

impl TempProject {
    /// Creates a unique temporary project path.
    pub(crate) fn new() -> Result<Self, std::time::SystemTimeError> {
        // The clock alone can repeat across parallel tests, and two tests sharing
        // a directory run each other's sources.
        static SEQUENCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        Ok(Self {
            path: std::env::temp_dir().join(format!(
                "smelt-cli-test-{}-{sequence}-{nonce}",
                std::process::id()
            )),
        })
    }

    /// Returns the temporary project path.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempProject {
    /// Remove the temporary project directory, ignoring errors.
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.path));
    }
}

/// Removes every unit of the package `name` from the Cargo build directory
/// `build_dir`, in both profiles, leaving the other packages' units.
///
/// Cargo (each `cargo()` is a bare command for it) does it itself, through `cargo clean`: the
/// layout of a build directory is private to Cargo and changes between
/// releases, so a cleanup that looks for file names silently stops matching.
/// It must be the Cargo that built there. It runs on an empty stand-in crate
/// of that name, because the crate that was built may be gone by now, or have
/// dependencies that do not resolve offline.
fn remove_package_units(cargo: impl Fn() -> Command, build_dir: &Path, name: &str) -> TestResult {
    let stand_in = TempProject::new()?;
    let manifest = stand_in.path().join("Cargo.toml");
    fs::create_dir_all(stand_in.path().join("src"))?;
    fs::write(
        &manifest,
        format!(
            "[workspace]\n\n[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n"
        ),
    )?;
    fs::write(stand_in.path().join("src/lib.rs"), "")?;
    fs::write(stand_in.path().join("src/main.rs"), "fn main() {}\n")?;
    // `cargo clean --package` covers one profile at a time.
    for profile in ["dev", "release"] {
        let output = cargo()
            .args(["clean", "--quiet", "--offline"])
            .args(["--profile", profile, "--package", name])
            .arg("--manifest-path")
            .arg(&manifest)
            .env("CARGO_BUILD_BUILD_DIR", build_dir)
            .env("CARGO_TARGET_DIR", stand_in.path().join("target"))
            .env("RUSTC", nested_rustc())
            .output()?;
        ensure(
            output.status.success(),
            format!(
                "cargo clean failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ),
        )?;
    }
    Ok(())
}

/// How many pooled build directories ([`BuildSlot`]) generated crates build in:
/// the most generated builds that run at once, across every test process.
///
/// `SMELT_GENERATED_TARGETS` overrides the default of three, the same knob and
/// default as the runtime tiers of `smelt-codegen-rust`.
fn build_slot_count() -> usize {
    std::env::var("SMELT_GENERATED_TARGETS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|count| *count > 0)
        .unwrap_or(3)
}

/// The `rustc` pooled builds use: `RUSTC` when set, else the `rustc` beside
/// the `cargo` that built this test.
///
/// Left to itself, a nested `cargo` finds `rustc` through the rustup proxy,
/// which picks the toolchain by `RUSTUP_TOOLCHAIN` or by the working
/// directory (a generated crate in the temp directory: the default
/// toolchain), so one slot could receive artifacts of two compilers.
fn nested_rustc() -> OsString {
    std::env::var_os("RUSTC").unwrap_or_else(|| {
        let beside = Path::new(env!("CARGO")).with_file_name("rustc");
        if beside.exists() {
            beside.into_os_string()
        } else {
            "rustc".into()
        }
    })
}

/// A command for the `cargo` that built this test, when it is still there.
///
/// The `cargo` on `PATH` is usually the rustup proxy, which spends more time
/// finding the toolchain than Cargo then spends on a small command, and may
/// find another toolchain than [`nested_rustc`].
pub(crate) fn nested_cargo() -> Command {
    let built_with = Path::new(env!("CARGO"));
    if built_with.exists() {
        Command::new(built_with)
    } else {
        Command::new("cargo")
    }
}

/// A short stable name of [`nested_rustc`] (a hash of its `rustc -vV`),
/// computed once per process.
///
/// Artifacts of two compilers in one build directory fail with E0514
/// ("compiled by an incompatible version of rustc"), so the pool is kept per
/// compiler.
fn rustc_identity() -> String {
    static IDENTITY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    IDENTITY
        .get_or_init(|| {
            let version = Command::new(nested_rustc())
                .arg("-vV")
                .output()
                .map_or_default(|output| output.stdout);
            // FNV-1a: stable across processes, unlike `DefaultHasher`.
            let hash = version
                .iter()
                .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                    (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
                });
            format!("rustc-{hash:016x}")
        })
        .clone()
}

/// One of the [`build_slot_count`] pooled Cargo build directories, held
/// exclusively (a file lock, so other test processes wait too) until dropped.
///
/// Every generated crate is its own workspace in a throwaway directory, so by
/// default each one compiled its dependencies (`tokio`, `chrono`, `regress`,
/// ...) from scratch: most of the CPU time of the parity suites. In a pooled
/// `build.build-dir` each dependency set compiles once per slot and is reused
/// by every later crate.
///
/// Generated crates of different tests share package names (`node_parity`),
/// and Cargo does not hash a workspace-root package's path into its unit
/// metadata, so a unit left behind could be judged fresh for the next crate of
/// that name and hand back the previous program. The slot is therefore held
/// for the whole build AND run, and dropping it removes the crate's own units
/// (also while unwinding from a failed assertion): the next crate in the slot
/// always compiles its own sources. Final binaries land in the crate's own
/// target directory.
pub(crate) struct BuildSlot {
    /// The build directory.
    dir: PathBuf,
    /// The generated crate's `[package]` name, whose units drop removes.
    package: Option<String>,
    /// The Cargo [`Self::apply`] pointed here, `None` while nothing was built.
    cargo: Option<BuildCargo>,
    /// Where the pool keeps the lock files of the current [`resolution_period`].
    kept_locks: PathBuf,
    /// The held lock; released when the slot drops.
    _lock: fs::File,
}

/// How long a dependency resolution is reused: one attempt of a CI run, or one
/// day elsewhere.
///
/// Generated manifests name version ranges, so the newest release that fits is
/// part of what the suites check. A CI run therefore never reads a resolution
/// of another run, whatever its caches restore. `var` reads the environment.
pub(crate) fn resolution_period(
    var: impl Fn(&str) -> Option<String>,
    now: SystemTime,
) -> TestResult<String> {
    const DAY: u64 = 24 * 60 * 60;
    if let Some(run) = var("GITHUB_RUN_ID") {
        let attempt = var("GITHUB_RUN_ATTEMPT").unwrap_or_default();
        return Ok(format!("run-{run}-{attempt}"));
    }
    let seconds = now.duration_since(UNIX_EPOCH)?.as_secs();
    Ok(format!("day-{}", seconds.div_euclid(DAY)))
}

/// The Cargo a generated crate was built with. The working directory is part
/// of it: rustup picks the toolchain by it.
struct BuildCargo {
    /// The program run.
    program: OsString,
    /// The directory it ran in, `None` for this process's own.
    current_dir: Option<PathBuf>,
}

impl BuildCargo {
    /// A bare command for this Cargo.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        if let Some(dir) = &self.current_dir {
            command.current_dir(dir);
        }
        command
    }
}

impl BuildSlot {
    /// Takes a free pooled build directory for the crate of `manifest`,
    /// waiting for one when all are taken.
    pub(crate) fn acquire(manifest: &Path) -> TestResult<Self> {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("generated-build-slots")
            .join(rustc_identity());
        Self::acquire_from(&root, build_slot_count(), manifest)
    }

    /// [`Self::acquire`] from a pool of `count` slots under `root`.
    pub(crate) fn acquire_from(root: &Path, count: usize, manifest: &Path) -> TestResult<Self> {
        fs::create_dir_all(root)?;
        let open = |slot: usize| -> io::Result<(usize, fs::File)> {
            let lock = fs::File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(root.join(format!("slot{slot}.lock")))?;
            Ok((slot, lock))
        };
        let period = resolution_period(|name| std::env::var(name).ok(), SystemTime::now())?;
        let held = |slot: usize, lock: fs::File| Self {
            dir: root.join(format!("slot{slot}")),
            kept_locks: root.join("resolved").join(&period),
            package: fs::read_to_string(manifest)
                .ok()
                .and_then(|text| package_name(&text)),
            cargo: None,
            _lock: lock,
        };
        for index in 0..count {
            let (slot, lock) = open(index)?;
            if lock.try_lock().is_ok() {
                return Ok(held(slot, lock));
            }
        }
        // All taken: wait on one, spreading waiters over the slots.
        let spread = usize::try_from(std::process::id()).unwrap_or_default();
        let (slot, lock) = open(spread.checked_rem(count).unwrap_or_default())?;
        lock.lock()?;
        Ok(held(slot, lock))
    }

    /// Points `command`'s Cargo at the slot, with the crate's final artifacts
    /// in its own `target/` beside `manifest`.
    ///
    /// The target directory is set rather than inherited: an exported
    /// `CARGO_TARGET_DIR` would put every generated crate's binary at one path,
    /// where parallel tests overwrite each other's program.
    ///
    /// Cargo starts in the crate's folder unless `command` names another: it
    /// reads the crate's `.cargo/config.toml` (AVX2) from there, and from
    /// `--manifest-path` it would not.
    pub(crate) fn apply(&mut self, command: &mut Command, manifest: &Path) {
        self.cargo = Some(BuildCargo {
            program: command.get_program().to_owned(),
            current_dir: command.get_current_dir().map(Path::to_owned),
        });
        let crate_dir = manifest.parent().unwrap_or_else(|| Path::new("."));
        if command.get_current_dir().is_none() {
            command.current_dir(crate_dir);
        }
        // Incremental state is useless for a crate built once.
        command
            .env("CARGO_BUILD_BUILD_DIR", &self.dir)
            .env("CARGO_TARGET_DIR", crate_dir.join("target"))
            .env("CARGO_INCREMENTAL", "0")
            .envs(parity_cache::GENERATED_PROFILE.iter().copied())
            .env("RUSTC", nested_rustc());
    }

    /// Gives the crate of `manifest` the lock file an earlier crate with the
    /// same manifest text resolved to in this [`resolution_period`], when it has
    /// none of its own.
    ///
    /// Resolving a generated manifest from nothing asks the registry about each
    /// dependency and costs more than the rest of Cargo's work on the crate. A
    /// lock only pins versions: Cargo still completes one that does not fit.
    pub(crate) fn lend_lock(&self, manifest: &Path) -> io::Result<()> {
        let lock = manifest.with_file_name("Cargo.lock");
        let kept = self.kept_lock(manifest)?;
        if !lock.exists() && kept.exists() {
            fs::copy(kept, lock)?;
        }
        Ok(())
    }

    /// Keeps the lock file `manifest` resolved to for [`Self::lend_lock`].
    pub(crate) fn keep_lock(&self, manifest: &Path) -> io::Result<()> {
        let lock = manifest.with_file_name("Cargo.lock");
        let kept = self.kept_lock(manifest)?;
        if lock.exists() && !kept.exists() {
            // Renamed into place: a test process killed while copying must not
            // leave half a lock file for every later run.
            let partial = self.dir.with_extension("lock-partial");
            fs::copy(lock, &partial)?;
            fs::create_dir_all(&self.kept_locks)?;
            fs::rename(partial, kept)?;
        }
        Ok(())
    }

    /// Where the pool keeps the lock file of a manifest with `manifest`'s text.
    fn kept_lock(&self, manifest: &Path) -> io::Result<PathBuf> {
        let text = fs::read(manifest)?;
        let name = format!("{}.lock", hex::encode(Sha256::digest(text)));
        Ok(self.kept_locks.join(name))
    }
}

impl Drop for BuildSlot {
    /// Removes the crate's own units from the slot, keeping the dependencies.
    ///
    /// A slot that cannot be cleaned is emptied instead: the next crate then
    /// recompiles its dependencies, where a unit left behind could hand it
    /// this crate's program.
    fn drop(&mut self) {
        let Some(cargo) = &self.cargo else {
            return;
        };
        let cleaned = self.package.as_deref().is_some_and(|package| {
            remove_package_units(|| cargo.command(), &self.dir, package).is_ok()
        });
        if !cleaned {
            drop(fs::remove_dir_all(&self.dir));
        }
    }
}

/// The `[package]` name of a generated `Cargo.toml`: its first `name = "..."`.
fn package_name(manifest: &str) -> Option<String> {
    manifest.lines().find_map(|line| {
        let after_key = line.trim().strip_prefix("name")?.trim_start();
        let value = after_key.strip_prefix('=')?.trim();
        Some(value.trim_matches('"').to_owned())
    })
}

/// The executables of one generated build, with the [`BuildSlot`] they were
/// built in: the slot stays held, so no other crate's build can replace them,
/// until this is dropped.
pub(crate) struct GeneratedBuild {
    /// Every executable the build reported, in build order.
    executables: Vec<PathBuf>,
    /// The pooled slot.
    _slot: BuildSlot,
}

impl GeneratedBuild {
    /// Every executable the build reported, in build order.
    pub(crate) fn executables(&self) -> &[PathBuf] {
        &self.executables
    }
}

/// Runs `cargo run --manifest-path` for a generated crate and returns stdout.
pub(crate) fn cargo_run_manifest(manifest: &Path) -> TestResult<String> {
    run_generated_crate(&mut nested_cargo(), manifest)
}

/// Replaces `from`, which must be there once, in the generated `main.rs` of
/// the crate in `dist`.
pub(crate) fn edit_generated_main(dist: &Path, from: &str, to: &str) -> TestResult {
    let main = dist.join("src/main.rs");
    let text = fs::read_to_string(&main)?;
    ensure_eq(
        &text.matches(from).count(),
        &1,
        format!("`{from}` in {}", main.display()),
    )?;
    fs::write(main, text.replacen(from, to, 1))?;
    Ok(())
}

/// Makes the thread that writes waiting Python prints sleep for a minute, so
/// that a print the program itself should have written stays unwritten.
pub(crate) fn hold_print_flusher_back(dist: &Path) -> TestResult {
    edit_generated_main(
        dist,
        "::std::time::Duration = ::std::time::Duration::from_millis(1);",
        "::std::time::Duration = ::std::time::Duration::from_secs(60);",
    )
}

/// Runs `check`, which builds the crate generated in `project_root/dist` and
/// looks at more than what it prints. It runs each time, since what it asks is
/// in no key: a pass only tells `scripts/parity.sh changed` that this test
/// passed on this very crate.
pub(crate) fn remembered(project_root: &Path, check: impl FnOnce() -> TestResult) -> TestResult {
    let test = std::thread::current();
    parity_cache::stores().check_each_time(
        &parity_cache::CrateRunKeyInput {
            crate_dir: &project_root.join("dist"),
            project_root,
            profile: "dev",
            comparison_mode: test.name().unwrap_or("unnamed"),
            args: &[],
            stdin: &[],
            env: &[],
            unset: &[],
            expected: "",
        },
        check,
    )
}

/// Builds the crate generated in `project_root/dist` and hands the path of its
/// binary to `check`, for a test that runs it in its own way ([`remembered`]).
pub(crate) fn with_generated_binary(
    project_root: &Path,
    check: impl FnOnce(&Path) -> TestResult,
) -> TestResult {
    remembered(project_root, || {
        let manifest = project_root.join("dist/Cargo.toml");
        // `_build` holds the build slot until the runs are over.
        let (binary, _build) = build_generated_crate(&mut nested_cargo(), &manifest)?;
        run_records::add(&manifest, Some(&binary), &run_records::Runs::InItsWay);
        check(&binary)
    })
}

/// Like [`cargo_run_manifest`], with the generated crate built in its
/// `release` profile: for a program whose run time is part of what the test
/// pins, which an unoptimized build would measure instead of the generated
/// code's algorithm.
pub(crate) fn cargo_run_manifest_release(manifest: &Path) -> TestResult<String> {
    let mut build =
        build_generated_artifacts(nested_cargo().arg("build").arg("--release"), manifest)?;
    run_records::add(manifest, None, &run_records::Runs::Unknown);
    let binary = build.executables.pop().ok_or_else(|| {
        io::Error::other(format!(
            "cargo built {} but reported no binary",
            manifest.display()
        ))
    })?;
    let output = output_within(
        &mut Command::new(&binary),
        program_run_limit(),
        "the generated program",
    )?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "generated crate failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// How long one run of a program under test (Node, `python3` or a generated
/// binary) may take before the harness kills it.
///
/// The programs these tests run finish in well under a second; the bound only
/// exists so a defect that makes either side loop fails the test with a clear
/// message instead of hanging the whole suite. `SMELT_TEST_RUN_TIMEOUT_SECS`
/// overrides it for a slow machine.
pub(crate) fn program_run_limit() -> Duration {
    const DEFAULT_SECS: u64 = 60;
    let secs = std::env::var("SMELT_TEST_RUN_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(DEFAULT_SECS);
    Duration::from_secs(secs)
}

/// Reads `pipe` to its end on its own thread; `None` reads nothing.
fn drain<R: io::Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut reader) = pipe {
            drop(reader.read_to_end(&mut bytes));
        }
        bytes
    })
}

/// Runs `command` to completion like [`Command::output`], but kills it once it
/// has run for `limit` and reports that as an error naming `what`.
///
/// Both pipes are drained on their own threads while the child runs, so a
/// child that fills a pipe buffer cannot deadlock against the wait, and the
/// output it printed before it was killed is part of the error.
pub(crate) fn output_within(
    command: &mut Command,
    limit: Duration,
    what: &str,
) -> TestResult<Output> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout_reader = drain(child.stdout.take());
    let stderr_reader = drain(child.stderr.take());
    let started = Instant::now();
    let exit = loop {
        if let Some(finished) = child.try_wait()? {
            break Some(finished);
        }
        if started.elapsed() >= limit {
            // The whole tree: killing `cargo` alone orphans the program it runs.
            drop(smelt_specialize::process_tree::kill_tree(&mut child));
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let joined = |handle: std::thread::JoinHandle<Vec<u8>>| {
        handle.join().map_err(|panic| {
            io::Error::other(format!("reading the output of {what} panicked: {panic:?}"))
        })
    };
    let stdout = joined(stdout_reader)?;
    let stderr = joined(stderr_reader)?;
    let Some(status) = exit else {
        return Err(io::Error::other(format!(
            "{what} did not finish within {}s and was killed (set SMELT_TEST_RUN_TIMEOUT_SECS to \
             raise the bound); a program that never ends is a defect on that side\n\
             stdout so far:\n{}\nstderr so far:\n{}",
            limit.as_secs(),
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        ))
        .into());
    };
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Builds a generated crate with `command` (a `cargo` command, possibly with
/// environment already set) and returns the path of its binary.
///
/// The build itself is not bounded: compile time depends on the machine and the
/// cache, and rustc does not loop on generated code. Only the run is.
fn build_generated_crate(
    command: &mut Command,
    manifest: &Path,
) -> TestResult<(PathBuf, GeneratedBuild)> {
    let mut build = build_generated_artifacts(command.arg("build"), manifest)?;
    let binary = build.executables.pop().ok_or_else(|| {
        io::Error::other(format!(
            "cargo built {} but reported no binary",
            manifest.display()
        ))
    })?;
    Ok((binary, build))
}

/// Compiles a generated crate's test harness with `command` (a `cargo`
/// command) and returns the paths of its test binaries, unrun.
///
/// The returned [`GeneratedBuild`] holds the build's [`BuildSlot`]: run the
/// binaries before dropping it.
pub(crate) fn build_generated_tests(
    command: &mut Command,
    manifest: &Path,
) -> TestResult<GeneratedBuild> {
    let build = build_generated_artifacts(command.arg("test").arg("--no-run"), manifest)?;
    for binary in build.executables() {
        run_records::add(manifest, Some(binary), &run_records::Runs::InItsWay);
    }
    Ok(build)
}

/// Runs each test binary of `binaries` under [`program_run_limit`] (with
/// `configure` applied) and returns their combined output, failing on the
/// first that is killed. The exit status is that of the first binary that
/// failed, or success.
pub(crate) fn run_generated_tests(
    binaries: &[PathBuf],
    configure: impl Fn(&mut Command),
) -> TestResult<Output> {
    let mut combined: Option<Output> = None;
    for binary in binaries {
        let mut run = Command::new(binary);
        configure(&mut run);
        let output = output_within(&mut run, program_run_limit(), "the generated tests")?;
        combined = Some(match combined {
            None => output,
            Some(mut acc) => {
                if acc.status.success() {
                    acc.status = output.status;
                }
                acc.stdout.extend(output.stdout);
                acc.stderr.extend(output.stderr);
                acc
            }
        });
    }
    combined.ok_or_else(|| io::Error::other("cargo built no test binary").into())
}

/// Runs `command` (a `cargo build` or `cargo test --no-run` already carrying
/// its subcommand) for `manifest` and returns every executable it reports, in
/// build order.
///
/// NOTE: Changes to build flags, `CARGO_INCREMENTAL`, or `BuildSlot` settings
/// here affect generated binaries and MUST bump `CRATE_CACHE_SCHEMA` in
/// `parity_cache.rs`.
pub(crate) fn build_generated_artifacts(
    command: &mut Command,
    manifest: &Path,
) -> TestResult<GeneratedBuild> {
    parity_cache::stores().ensure_may_run()?;
    let mut slot = BuildSlot::acquire(manifest)?;
    slot.apply(command, manifest);
    slot.lend_lock(manifest)?;
    let output = command
        .arg("--quiet")
        .arg("--message-format=json-render-diagnostics")
        .arg("--manifest-path")
        .arg(manifest)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "generated crate failed to build\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    slot.keep_lock(manifest)?;
    let mut executables = Vec::new();
    for line in String::from_utf8(output.stdout)?.lines() {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if message.get("reason").and_then(serde_json::Value::as_str) == Some("compiler-artifact")
            && let Some(path) = message
                .get("executable")
                .and_then(serde_json::Value::as_str)
        {
            executables.push(PathBuf::from(path));
        }
    }
    Ok(GeneratedBuild {
        executables,
        _slot: slot,
    })
}

/// Builds the generated crate through `command`, then runs its binary under
/// [`program_run_limit`] with `configure` applied, and returns stdout.
fn run_generated_crate_with(
    command: &mut Command,
    manifest: &Path,
    configure: impl Fn(&mut Command),
) -> TestResult<String> {
    // `_build` holds the build slot until the run is over.
    let (binary, _build) = build_generated_crate(command, manifest)?;
    let mut run = Command::new(&binary);
    configure(&mut run);
    let output = output_within(&mut run, program_run_limit(), "the generated program")?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "generated crate failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    run_records::add(
        manifest,
        Some(&binary),
        &run_records::Runs::Once(&configure),
    );

    Ok(String::from_utf8(output.stdout)?)
}

/// Builds a generated crate through `command` (a `cargo` command, possibly
/// with environment already set), runs it bounded, and returns stdout.
fn run_generated_crate(command: &mut Command, manifest: &Path) -> TestResult<String> {
    run_generated_crate_with(command, manifest, |_| {})
}

/// The first Node.js release that runs TypeScript with
/// `--experimental-transform-types` (type stripping plus the transforms for
/// enums, namespaces and parameter properties).
const NODE_TRANSFORM_TYPES_MIN: (u32, u32) = (22, 7);

/// Whether a `node` able to run TypeScript is on `PATH`, probed once per test
/// binary.
///
/// The real-runtime oracle is skip-if-absent, like every other test here that
/// needs an external tool: a missing `node`, or one older than
/// [`NODE_TRANSFORM_TYPES_MIN`], skips the oracle half of a check with one
/// `eprintln` note rather than failing it. CI installs a pinned Node (see the
/// `actions/setup-node` steps in `.github/workflows/ci.yml`), so there the
/// oracle always runs.
#[expect(
    clippy::print_stderr,
    reason = "a skipped oracle check must say so in the test output"
)]
pub(crate) fn node_runs_typescript() -> bool {
    static PROBE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PROBE.get_or_init(|| {
        let Ok(output) = Command::new("node").arg("--version").output() else {
            eprintln!("note: `node` is not on PATH; skipping the Node oracle checks");
            return false;
        };
        let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let mut parts = version
            .trim_start_matches('v')
            .split('.')
            .map(|part| part.parse::<u32>().unwrap_or(0));
        let found = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        if !output.status.success() || found < NODE_TRANSFORM_TYPES_MIN {
            eprintln!(
                "note: `node` {version} cannot run --experimental-transform-types (needs >= {}.{}); skipping the Node oracle checks",
                NODE_TRANSFORM_TYPES_MIN.0, NODE_TRANSFORM_TYPES_MIN.1
            );
            return false;
        }
        true
    })
}

/// What [`node_runs_typescript`] looks for, as a skip names it.
pub(crate) const NODE_ORACLE: &str = "a `node` that runs TypeScript";

/// Whether `npm` is on `PATH`, probed once per test binary.
///
/// Needed only by an oracle program with npm dependencies (see
/// [`node_typescript_stdout`]); without it that program's oracle check is
/// skipped with one note, like a missing `node`.
#[expect(
    clippy::print_stderr,
    reason = "a skipped oracle check must say so in the test output"
)]
pub(crate) fn npm_available() -> bool {
    static PROBE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PROBE.get_or_init(|| {
        let available = Command::new("npm")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success());
        if !available {
            eprintln!("note: `npm` is not on PATH; skipping the Node oracle checks of programs with npm dependencies");
        }
        available
    })
}

/// Runs a TypeScript program under real Node and returns its stdout.
///
/// `files` are `(relative path, source)` pairs written into a fresh directory;
/// `entry` is the one Node runs, as
/// `node --experimental-transform-types --no-warnings <entry>`.
///
/// # The environment is the target profile's, not the host's
///
/// Smelt compiles for a fixed Node profile whose `TZ` is fixed at COMPILE time
/// (see `smelt_stdlib::NODE_PROFILE_TIMEZONE`); every other `process.env`
/// variable is read at run time. The oracle runs Node under a cleared
/// environment with only `TZ` set, so a golden cannot depend on the machine or
/// CI runner it was recorded on.
/// Only `PATH` is carried over, so `node` itself and anything it spawns
/// resolve.
///
/// # npm dependencies
///
/// A program that imports an npm package at run time (not `import type`, which
/// Node strips) lists the package in a `package.json` among `files`, pinned to
/// an exact version. The oracle installs it with `npm install` before running
/// Node; Smelt itself never reads that file (it models or lowers the package).
/// [`ensure_node_agrees`] skips such a program when `npm` is absent, and an
/// install that fails is an error, not a skip.
pub(crate) fn node_typescript_stdout(files: &[(&str, &str)], entry: &str) -> TestResult<String> {
    node_typescript_stdout_in_zone(files, entry, smelt_stdlib::NODE_PROFILE_TIMEZONE)
}

/// [`node_typescript_stdout`] with `TZ` set to `zone` instead of the Node
/// profile's zone, for a program whose output is local time.
pub(crate) fn node_typescript_stdout_in_zone(
    files: &[(&str, &str)],
    entry: &str,
    zone: &str,
) -> TestResult<String> {
    node_typescript_streams_in_zone(files, entry, zone).map(|(stdout, _)| stdout)
}

/// [`node_typescript_stdout_in_zone`], returning stdout and stderr.
pub(crate) fn node_typescript_streams_in_zone(
    files: &[(&str, &str)],
    entry: &str,
    zone: &str,
) -> TestResult<(String, String)> {
    let project = TempProject::new()?;
    let root = project.path().join("node-oracle");
    for (relative, source) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, source)?;
    }
    if files
        .iter()
        .any(|(relative, _)| *relative == "package.json")
    {
        let output = Command::new("npm")
            .current_dir(&root)
            .args([
                "install",
                "--no-audit",
                "--no-fund",
                "--ignore-scripts",
                "--loglevel=error",
            ])
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "npm install failed for the {entry} oracle\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ))
            .into());
        }
    }
    let mut command = Command::new("node");
    command
        .current_dir(&root)
        .env_clear()
        .env("TZ", zone)
        .arg("--experimental-transform-types")
        .arg("--no-warnings")
        .arg(entry);
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    let output = output_within(
        &mut command,
        program_run_limit(),
        &format!("node on {entry}"),
    )?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "node failed on {entry}\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok((
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?,
    ))
}

/// Asserts a golden stdout is what real Node prints for the same program.
///
/// Design adapted from Bun's `--aot` (oven-sh/bun#45631), which debugs compiled
/// output by comparing it with the same program run by the runtime
/// (`docs/bundler/aot-debugging.mdx`); here the runtime is Node itself.
///
/// The generated program is compared against the golden elsewhere; this is the
/// other half that keeps the golden honest. Without it a golden recorded from
/// Smelt's own output (`[1.0, 2.0, 3.0]` for `console.log([1, 2, 3])`) passed
/// for as long as Smelt kept printing it. Skips, with a note, when no
/// TypeScript-capable `node` is available.
pub(crate) fn ensure_node_agrees(
    files: &[(&str, &str)],
    entry: &str,
    expected_stdout: &str,
    name: &str,
) -> TestResult {
    ensure_node_agrees_in_zone(
        files,
        entry,
        expected_stdout,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
    )
}

/// [`ensure_node_agrees`] with `node` run in time zone `zone`.
pub(crate) fn ensure_node_agrees_in_zone(
    files: &[(&str, &str)],
    entry: &str,
    expected_stdout: &str,
    name: &str,
    zone: &str,
) -> TestResult {
    if !node_runs_typescript() {
        return missing_prerequisite(name, NODE_ORACLE);
    }
    if files
        .iter()
        .any(|(relative, _)| *relative == "package.json")
        && !npm_available()
    {
        return missing_prerequisite(name, "npm");
    }
    let input = parity_cache::OracleKeyInput {
        tool: "node",
        zone,
        entry,
        files,
        expected_stdout,
    };
    parity_cache::stores().check_oracle(&input, || {
        let node_stdout = node_typescript_stdout_in_zone(files, entry, zone)?;
        ensure(
            node_stdout == expected_stdout,
            format!(
                "{name}: the golden stdout is not what `node` prints for the same source\n--- node\n{node_stdout}--- golden\n{expected_stdout}"
            ),
        )
    })
}

/// Runs the `smelt` binary from the workspace root with extra environment.
pub(crate) fn smelt_with_env(args: &[&str], env: &[(&str, &Path)]) -> TestResult<String> {
    let mut command = Command::new(smelt_bin::smelt_bin()?);
    command.current_dir(workspace_root()?).args(args);
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "smelt failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// Parameters for [`verify_generated_crate_stdout`].
#[non_exhaustive]
pub(crate) struct CachedCrateCheck<'a> {
    /// Temporary project root holding source fixtures and `dist/`.
    pub(crate) project_root: &'a Path,
    /// Cargo profile (`"dev"` or `"release"`).
    pub(crate) profile: &'a str,
    /// Test helper comparison mode included in the cache key.
    pub(crate) comparison_mode: &'a str,
    /// Environment variables explicitly set when running the generated binary.
    pub(crate) env: &'a [(&'a str, &'a str)],
    /// Environment variables explicitly unset when running the generated binary.
    pub(crate) unset: &'a [&'a str],
    /// Expected standard output.
    pub(crate) expected: &'a str,
    /// Diagnostic label printed on mismatch.
    pub(crate) mismatch_label: &'a str,
}

/// Verifies that building and running the generated crate in `project_root/dist`
/// produces `expected`, unless a store of [`parity_cache`] says that this very
/// crate already did.
pub(crate) fn verify_generated_crate_stdout(
    check: &CachedCrateCheck<'_>,
    run: impl FnOnce(&Path) -> TestResult<String>,
) -> TestResult {
    verify_generated_crate_stdout_in(parity_cache::stores(), check, run)
}

/// [`verify_generated_crate_stdout`] against explicit stores.
pub(crate) fn verify_generated_crate_stdout_in(
    stores: &parity_cache::ParityStores,
    check: &CachedCrateCheck<'_>,
    run: impl FnOnce(&Path) -> TestResult<String>,
) -> TestResult {
    let crate_dir = check.project_root.join("dist");
    let input = parity_cache::CrateRunKeyInput {
        crate_dir: &crate_dir,
        project_root: check.project_root,
        profile: check.profile,
        comparison_mode: check.comparison_mode,
        args: &[],
        stdin: &[],
        env: check.env,
        unset: check.unset,
        expected: check.expected,
    };
    stores.check_crate(&input, || {
        let stdout = run(&crate_dir.join("Cargo.toml"))?;
        ensure_eq(
            &stdout.as_str(),
            &check.expected,
            format!(
                "{}\n--- actual\n{stdout}--- expected\n{}",
                check.mismatch_label, check.expected
            ),
        )
    })
}

/// Verifies that the generated program in `project_root/dist`, built and run
/// with nothing set for it, prints `expected`: the check of every test that
/// only reads the program's stdout.
pub(crate) fn ensure_program_prints(
    project_root: &Path,
    expected: &str,
    label: impl AsRef<str>,
) -> TestResult {
    verify_generated_crate_stdout(
        &CachedCrateCheck {
            project_root,
            profile: "dev",
            comparison_mode: "stdout",
            env: &[],
            unset: &[],
            expected,
            mismatch_label: label.as_ref(),
        },
        cargo_run_manifest,
    )
}

/// Builds the project at `root` with `smelt`, then [`ensure_program_prints`].
pub(crate) fn ensure_build_prints(
    root: &Path,
    expected: &str,
    label: impl AsRef<str>,
) -> TestResult {
    smelt_in(root, &["build"])?;
    ensure_program_prints(root, expected, label)
}

/// Runs `cargo run --manifest-path` with `env` set (and every name in `unset`
/// removed) for the generated program, and returns stdout.
pub(crate) fn cargo_run_manifest_with_env(
    manifest: &Path,
    env: &[(&str, &str)],
    unset: &[&str],
) -> TestResult<String> {
    run_generated_crate_with(&mut nested_cargo(), manifest, |run| {
        for (key, value) in env {
            run.env(key, value);
        }
        for key in unset {
            run.env_remove(key);
        }
    })
}

/// Builds a generated crate's tests, runs them under [`program_run_limit`],
/// and returns stdout.
pub(crate) fn cargo_test_manifest(manifest: &Path) -> TestResult<String> {
    let build = build_generated_tests(&mut nested_cargo(), manifest)?;
    let output = run_generated_tests(build.executables(), |_| {})?;

    if !output.status.success() {
        return Err(io::Error::other(format!(
            "generated crate tests failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }

    Ok(String::from_utf8(output.stdout)?)
}

/// Converts a path to UTF-8 for CLI arguments.
pub(crate) fn utf8_path(path: &Path) -> Result<String, io::Error> {
    path.to_str().map(ToOwned::to_owned).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("path is not valid UTF-8: {}", path.display()),
        )
    })
}

/// Returns the absolute path to an end-to-end example fixture.
pub(crate) fn example_dir(name: &str) -> TestResult<PathBuf> {
    Ok(workspace_root()?
        .join("examples/typescript/end-to-end")
        .join(name))
}

/// Every end-to-end example of `language` (`typescript`, `python`): each
/// directory of `examples/<language>/end-to-end` holding `input`, sorted.
///
/// A directory scan rather than a hand-kept list, so an example added without
/// a list entry cannot go unverified (CI's sharding already scans the same
/// directory). An empty scan is an error: a moved corpus must not pass as
/// "every example matched".
pub(crate) fn example_names(language: &str, input: &str) -> TestResult<Vec<String>> {
    let root = workspace_root()?
        .join("examples")
        .join(language)
        .join("end-to-end");
    let mut names = Vec::new();
    for entry in fs::read_dir(&root)? {
        let path = entry?.path();
        if path.join(input).is_file()
            && let Some(name) = path.file_name().and_then(|name| name.to_str())
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    ensure(
        !names.is_empty(),
        format!("no `{input}` example under {}", root.display()),
    )?;
    Ok(names)
}

/// The body of the generated top-level function `name` in `program`. An
/// indented one is a method, of a runtime type most often (`fn keys`).
pub(crate) fn generated_fn<'program>(
    program: &'program str,
    name: &str,
) -> TestResult<&'program str> {
    let declaration = format!("fn {name}");
    program
        .match_indices(&declaration)
        .filter_map(|(at, _)| {
            let (before, found) = program.split_at_checked(at)?;
            Some((before, found.strip_prefix(&declaration)?))
        })
        .find(|(before, rest)| {
            let line = before.rsplit('\n').next().unwrap_or(before);
            !line.starts_with(' ') && rest.starts_with(['(', '<'])
        })
        .and_then(|(_, rest)| rest.split("\n}\n").next())
        .ok_or_else(|| format!("no `{name}` in the generated program").into())
}

/// The text of the first generated method `name` that borrows its receiver.
pub(crate) fn generated_method<'program>(
    program: &'program str,
    name: &str,
) -> TestResult<&'program str> {
    program
        .split_once(&format!("    fn {name}(&self"))
        .and_then(|(_, found)| found.split("\n    }\n").next())
        .ok_or_else(|| format!("no method `{name}` in the generated program").into())
}

/// The fields that the generated record `name` stores, each as `name: type,`, wherever it
/// has them: in the struct itself, or behind its handle in `Cell`s of their own and in the
/// one `RefCell` for the others. A field in a `Cell` is listed at the type it holds.
#[allow(
    dead_code,
    clippy::allow_attributes,
    reason = "shared harness: only some test binaries look at records"
)]
pub(crate) fn stored_fields(program: &str, name: &str) -> TestResult<Vec<String>> {
    let parts: Vec<&str> = ["Shared", "Cells", "Inner", ""]
        .iter()
        .filter_map(|part| {
            let head = format!("struct {name}{part}");
            program
                .split(&head)
                .skip(1)
                .filter_map(|rest| rest.split_once(" {\n"))
                .find(|(generics, _)| {
                    generics.is_empty() || (generics.starts_with('<') && !generics.contains('\n'))
                })
                .and_then(|(_, body)| body.split("}\n").next())
        })
        .collect();
    if parts.is_empty() {
        return Err(format!("`{name}` is no struct of the generated program").into());
    }
    let holds_others = |line: &str| {
        [
            "smelt_rest: ",
            "smelt_cells: ",
            "__smelt_base: ",
            "_smelt_phantom: ",
        ]
        .iter()
        .any(|own| line.starts_with(own))
    };
    Ok(parts
        .iter()
        .flat_map(|part| part.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty() && !holds_others(line))
        .map(|line| {
            line.split_once(": ::std::cell::Cell<")
                .and_then(|(field, ty)| Some(format!("{field}: {},", ty.strip_suffix(">,")?)))
                .unwrap_or_else(|| line.to_owned())
        })
        .collect())
}

/// Fails unless the record `name` stores just `fields` (`"a: f64, b: Option<JsString>,"`),
/// in any order ([`stored_fields`]).
#[allow(
    dead_code,
    clippy::allow_attributes,
    reason = "shared harness: only some test binaries look at records"
)]
pub(crate) fn ensure_stores(program: &str, name: &str, fields: &str) -> TestResult {
    let stored = stored_fields(program, name)?;
    ensure(
        stored.join(" ").len() == fields.len() && stored.iter().all(|own| fields.contains(own)),
        format!("`{name}` stores {stored:?}, not `{fields}`"),
    )
}

/// Fails unless the record `name` stores each of `fields`, whatever else it does
/// ([`stored_fields`]).
#[allow(
    dead_code,
    clippy::allow_attributes,
    reason = "shared harness: only some test binaries look at records"
)]
pub(crate) fn ensure_stores_among(program: &str, name: &str, fields: &[&str]) -> TestResult {
    let stored = stored_fields(program, name)?;
    fields.iter().try_for_each(|field| {
        ensure(
            stored.iter().any(|own| own == field),
            format!("`{name}` stores {stored:?}, without `{field}`"),
        )
    })
}

/// Whether some struct of the generated program has `field` (`"size: f64,"`), in a `Cell`
/// of its own or not.
#[allow(
    dead_code,
    clippy::allow_attributes,
    reason = "shared harness: only some test binaries look at records"
)]
pub(crate) fn some_record_stores(program: &str, field: &str) -> bool {
    let in_a_cell = field
        .trim_end_matches(',')
        .split_once(": ")
        .map(|(name, ty)| format!("{name}: ::std::cell::Cell<{ty}>,"));
    program
        .lines()
        .map(str::trim)
        .any(|line| line == field || Some(line) == in_a_cell.as_deref())
}

/// Whether the program builds a new object of the shared record `name`.
#[allow(
    dead_code,
    clippy::allow_attributes,
    reason = "shared harness: only some test binaries look at records"
)]
pub(crate) fn builds_shared(program: &str, name: &str) -> bool {
    program.contains(&format!("Rc::new({name}Shared {{"))
        || program.contains(&format!("RefCell::new({name}Inner {{"))
}

/// Checks that `program` has each of `declared`, the start of a declaration or a field,
/// in a `Cell` of its own or not.
pub(crate) fn ensure_declared(program: &str, declared: &[&str]) -> TestResult {
    for line in declared {
        ensure(
            program
                .lines()
                .map(|own| own.trim_start().replacen(": ::std::cell::Cell<", ": ", 1))
                .any(|own| own.starts_with(line)),
            format!("no `{line}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Fails the test when `condition` is false.
pub(crate) fn ensure(condition: bool, message: impl Into<String>) -> TestResult {
    if condition {
        Ok(())
    } else {
        Err(io::Error::other(message.into()).into())
    }
}

/// Fails the test when `actual` and `expected` differ.
pub(crate) fn ensure_eq<T>(actual: &T, expected: &T, message: impl Into<String>) -> TestResult
where
    T: PartialEq + std::fmt::Debug,
{
    if actual == expected {
        Ok(())
    } else {
        Err(io::Error::other(message.into()).into())
    }
}

/// Verifies the HIR and MIR dumps of one example against its golden files.
///
/// Split out of the end-to-end verifier so the Python corpus, which has no
/// generated-Rust or runtime tier yet, can reuse the same golden comparison.
///
/// The HIR golden exists because the `smelt-hir` formatter was otherwise almost
/// unexercised: `dump-hir` ran in exactly two CLI tests, one of them over a
/// one-line file, which left `format/call.rs` at 1.9% line coverage and
/// `format/map.rs` at 0% while `ExprKind` has many variants. The formatter is
/// what `skills/smelt-debug-workflow` and every human or agent debugging a
/// lowering issue reads, so a `todo!()` or a silently wrong arm in it is
/// expensive and was invisible.
pub(crate) fn verify_example_dumps(name: &str, example: &Path, input: &Path) -> TestResult {
    let workspace_root = workspace_root()?;
    let input_path = input.strip_prefix(workspace_root)?;
    let input_arg = utf8_path(input_path)?;

    ensure_dump_matches(
        "HIR",
        name,
        &example.join("expected.hir"),
        "dump-hir",
        &input_arg,
    )?;
    ensure_dump_matches(
        "MIR",
        name,
        &example.join("expected.mir"),
        "dump-mir",
        &input_arg,
    )?;

    Ok(())
}

/// Compares one `smelt dump-*` output against its committed golden.
///
/// The HIR and MIR halves of `verify_example_dumps` were the same three lines
/// twice over, which also put `expected_hir`/`expected_mir` and
/// `actual_hir`/`actual_mir` in one scope — four bindings distinguished only by
/// a three-letter suffix. One helper says it once.
fn ensure_dump_matches(
    kind: &str,
    name: &str,
    golden_path: &Path,
    dump_command: &str,
    input_arg: &str,
) -> TestResult {
    let golden = fs::read_to_string(golden_path)?;
    let dumped = smelt(&[dump_command, input_arg])?;
    ensure_eq(&dumped, &golden, format!("{kind} mismatch for {name}"))
}

/// Returns the absolute path to a Python end-to-end example fixture.
pub(crate) fn python_example_dir(name: &str) -> TestResult<PathBuf> {
    Ok(workspace_root()?
        .join("examples/python/end-to-end")
        .join(name))
}

/// Verifies the HIR and MIR dumps for a single Python end-to-end example.
///
/// The Python corpus shipped as fixtures that no test read, so nothing noticed
/// if the Python frontend stopped lowering them; this is the tier that reads
/// them.
pub(crate) fn verify_python_end_to_end_example(name: &str) -> TestResult {
    let example = python_example_dir(name)?;
    let input = example.join("input.py");
    verify_example_dumps(name, &example, &input)?;

    // The runtime tier: build the generated crate, run it, and compare its
    // stdout with the golden, which is in turn checked against `python3`.
    // The manifest is the harness's own minimal one (as on the TypeScript
    // path) rather than the example's `Smelt.toml`, whose `[rust.dependencies]`
    // would compile a web stack the program never uses.
    let source = fs::read_to_string(&input)?;
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(project_path.join("src/main.py"), &source)?;
    fs::write(
        project_path.join("Smelt.toml"),
        format!(
            r#"[project]
name = "py-example"
version = "0.1.0"

[sources]
entries = ["src/main.py"]

[output]
target = "./dist"
crate-name = "py_e2e_{name}"
build = false
"#
        ),
    )?;
    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;
    let expected_stdout = fs::read_to_string(example.join("expected.stdout"))?;
    ensure_program_prints(
        project_path,
        &expected_stdout,
        format!("{name}: runtime stdout mismatch"),
    )?;
    ensure_python_agrees(&source, &expected_stdout, name)
}

/// The first `CPython` release with structural pattern matching (`match`), which
/// the Python corpus uses.
const PYTHON_MIN: (u32, u32) = (3, 10);

/// What [`python_runs_corpus`] looks for, as a skip names it.
pub(crate) const PYTHON_ORACLE: &str = "a `python3` able to run the corpus";

/// Whether a `python3` able to run the corpus is on `PATH`, probed once.
///
/// Skip-if-absent, like [`node_runs_typescript`]: a missing or too-old
/// interpreter skips the oracle half of the check with one note.
#[expect(
    clippy::print_stderr,
    reason = "a skipped oracle check must say so in the test output"
)]
pub(crate) fn python_runs_corpus() -> bool {
    static PROBE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PROBE.get_or_init(|| {
        let Ok(output) = Command::new("python3").arg("--version").output() else {
            eprintln!("note: `python3` is not on PATH; skipping the Python oracle checks");
            return false;
        };
        let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let mut parts = version
            .trim_start_matches("Python ")
            .split('.')
            .map(|part| part.parse::<u32>().unwrap_or(0));
        let found = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        if !output.status.success() || found < PYTHON_MIN {
            eprintln!(
                "note: `python3` {version} is older than {}.{}; skipping the Python oracle checks",
                PYTHON_MIN.0, PYTHON_MIN.1
            );
            return false;
        }
        true
    })
}

/// Asserts a Python golden stdout is what `python3` prints for the source.
///
/// Runs the program isolated (`-I`: no user site, no environment-driven
/// imports) from a fresh directory, so nothing on the host can change what it
/// prints.
pub(crate) fn ensure_python_agrees(source: &str, expected_stdout: &str, name: &str) -> TestResult {
    if !python_runs_corpus() {
        return missing_prerequisite(name, PYTHON_ORACLE);
    }
    let input = parity_cache::OracleKeyInput {
        tool: "python3",
        zone: "",
        entry: "main.py",
        files: &[("main.py", source)],
        expected_stdout,
    };
    parity_cache::stores().check_oracle(&input, || {
        let project = TempProject::new()?;
        let root = project.path().join("python-oracle");
        fs::create_dir_all(&root)?;
        fs::write(root.join("main.py"), source)?;
        let output = output_within(
            Command::new("python3")
                .current_dir(&root)
                .arg("-I")
                .arg("main.py"),
            program_run_limit(),
            &format!("python3 on {name}"),
        )?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "python3 failed on {name}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stderr)
            ))
            .into());
        }
        let python_stdout = String::from_utf8(output.stdout)?;
        ensure(
            python_stdout == expected_stdout,
            format!(
                "{name}: the golden stdout is not what `python3` prints for the same source\n--- python3\n{python_stdout}--- golden\n{expected_stdout}"
            ),
        )
    })
}

/// The env var that turns the golden comparison into a golden REWRITE.
///
/// `scripts/regen-example-rust.sh` sets it. Owning the concatenation format in
/// exactly one place is the point: a shell script that rebuilt the same
/// sectioned text would be a second implementation to drift from this one, and
/// the golden it produced would differ from the one the test demands in ways
/// nothing would notice until a regeneration broke the suite.
const UPDATE_EXAMPLE_RUST_VAR: &str = "SMELT_UPDATE_EXAMPLE_RUST";

/// The env var that narrows a run to a few examples, comma-separated.
///
/// The corpus is verified by a few `#[test]`s that each loop over a share of the
/// names, so `cargo test`'s own name filter cannot select a fixture.
const EXAMPLE_ONLY_VAR: &str = "SMELT_EXAMPLE_ONLY";

/// What the temp project's own directory is written as in a golden.
const EXAMPLE_PROJECT_PLACEHOLDER: &str = "<example>";

/// Whether this run rewrites the generated-Rust goldens instead of asserting.
///
/// Only the exact value `1` blesses (what `scripts/regen-example-rust.sh`
/// exports): `=0`, an empty value or a stray shell-profile export must not turn
/// the golden comparison into a rewrite that always passes. Under CI it never
/// blesses, and says so instead of silently comparing.
fn update_example_rust() -> bool {
    let requested = std::env::var(UPDATE_EXAMPLE_RUST_VAR).is_ok_and(|value| value == "1");
    assert!(
        !(requested && std::env::var_os("CI").is_some()),
        "{UPDATE_EXAMPLE_RUST_VAR}=1 rewrites the goldens it should verify; it is refused under CI"
    );
    requested
}

/// Whether `name` is one of the examples this run was narrowed to.
///
/// Unset means every example, which is what `cargo test` always wants.
pub(crate) fn example_is_selected(name: &str) -> bool {
    std::env::var(EXAMPLE_ONLY_VAR).map_or(true, |only| {
        only.split(',').any(|selected| selected.trim() == name)
    })
}

/// Concatenate every generated `.rs` file under `dist_src` into one text.
///
/// The order is deterministic and readable rather than alphabetical:
/// `main.rs` comes first because it is the crate root — it carries the runtime
/// prelude and the `mod` declarations that name the rest — and the remaining
/// files follow sorted by name.
///
/// The FIRST section carries no header, so a single-file program's text is
/// byte-for-byte its `main.rs` and the goldens of the 48 fixtures that never
/// split did not move when this replaced the `main.rs`-only comparison. Each
/// later section is introduced by `// ==== <file>`, which is a Rust comment, so
/// the golden as a whole still reads as Rust.
///
/// `project_root` is redacted out of the text. A split module carries a
/// `// source: <path>` provenance comment naming the file it was lowered from,
/// and under this harness that path is the temp project's — a directory whose
/// name holds the test process's PID and a nanosecond timestamp, so leaving it
/// in would make every golden differ from itself on the next run. The
/// placeholder is the test's own scratch location standing in for itself and
/// nothing else; every other byte is the emitter's.
fn generated_rust_sections(dist_src: &Path, project_root: &Path) -> TestResult<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dist_src)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "rs")
            && let Some(name) = path.file_name().and_then(|name| name.to_str())
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    if let Some(index) = names.iter().position(|name| name == "main.rs") {
        let root = names.remove(index);
        names.insert(0, root);
    }
    let mut sections = String::new();
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            sections.push('\n');
            sections.push_str("// ==== ");
            sections.push_str(name);
            sections.push('\n');
        }
        sections.push_str(&fs::read_to_string(dist_src.join(name))?);
    }
    let root = utf8_path(project_root)?;
    Ok(sections.replace(&root, EXAMPLE_PROJECT_PLACEHOLDER))
}

/// Verifies the compiled output for a single end-to-end example fixture.
///
/// What it writes and what it prints are both checked, so that a text that is
/// out of date hides no wrong output.
pub(crate) fn verify_end_to_end_example(name: &str) -> TestResult {
    let example = example_dir(name)?;
    let input = example.join("input.ts");
    let dumps = verify_example_dumps(name, &example, &input);

    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    fs::write(
        project_path.join("src/main.ts"),
        fs::read_to_string(&input)?,
    )?;
    // The allocator and the AVX2 check are the same text in every program:
    // `build_profile_cli_tests` covers them, and the goldens show the example.
    fs::write(
        project_path.join("Smelt.toml"),
        format!(
            r#"[project]
name = "example-app"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "e2e_{name}"
build = false

[rust]
allocator = "system"
avx2 = false
"#
        ),
    )?;

    let manifest = project_path.join("Smelt.toml");
    let manifest_arg = utf8_path(&manifest)?;
    smelt(&["--manifest-path", &manifest_arg, "build"])?;

    // EVERY generated file, not just `main.rs`. A program whose lowering
    // splits into modules puts its user code in `source_<entry>.rs` and leaves
    // `main.rs` holding the prelude and a `mod` declaration — so comparing
    // `main.rs` alone golden-checked the PRELUDE and nothing the fixture was
    // written to exercise. 32 of the corpus's 82 fixtures were in that state,
    // which is why a feature could change its own emitted Rust with every
    // golden still passing.
    let golden_path = example.join("expected.rs");
    let actual_rs = generated_rust_sections(&project_path.join("dist/src"), project_path)?;
    let text = if update_example_rust() {
        fs::write(&golden_path, &actual_rs)?;
        Ok(())
    } else {
        let expected_rs = fs::read_to_string(&golden_path)?;
        ensure_eq(
            &actual_rs,
            &expected_rs,
            format!("Rust mismatch for {name}"),
        )
    };

    let expected_stdout = fs::read_to_string(example.join("expected.stdout"))?;
    let output = ensure_program_prints(
        project_path,
        &expected_stdout,
        format!("runtime stdout mismatch for {name}"),
    );
    // The golden itself must be Node's answer, or the comparison above only
    // proves Smelt agrees with an earlier Smelt.
    let source = fs::read_to_string(&input)?;
    let node = ensure_node_agrees(&[("main.ts", &source)], "main.ts", &expected_stdout, name);
    every_failure([dumps, text, output, node])
}

/// One error that names every failure of `results`, after all of them have run.
pub(crate) fn every_failure(results: impl IntoIterator<Item = TestResult>) -> TestResult {
    let failures: Vec<String> = results
        .into_iter()
        .filter_map(|result| result.err().map(|error| error.to_string()))
        .collect();
    ensure(failures.is_empty(), failures.join("\n"))
}
