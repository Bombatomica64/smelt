//! `smelt tune`: a program built from a recording of how it runs.
//!
//! This is rustc's profile-guided optimization, with its own tools: a build
//! that counts (`-Cprofile-generate`), a run of the user's, `llvm-profdata` to
//! merge the counts, and a build that reads them (`-Cprofile-use`). The merged
//! recording stays beside `Smelt.toml`, so a later build (`--recorded`, in CI
//! for one) needs no run and no `llvm-profdata`.
//!
//! An old recording does no harm. The compiler looks each function up by name
//! and by the shape of its code, and builds the ones that changed as it always
//! does. A file it cannot read, such as one of another Rust, is left out with a
//! warning. What the program computes never depends on it.

use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf, absolute},
    process::{Command, Stdio},
};

use sha2::{Digest as _, Sha256};

use crate::CliResult;
use crate::config::{Config, OutputKind};
use crate::source_files::resolve_manifest_path;

/// What to record and where.
pub(crate) struct TuneOptions<'a> {
    /// The project.
    pub(crate) config: &'a Config,
    /// Its `Smelt.toml`.
    pub(crate) manifest_path: &'a Path,
    /// The recording; `<crate name>.profdata` beside `Smelt.toml` when absent.
    pub(crate) recording: Option<&'a Path>,
    /// What makes the recording, or `None` to use the one of an earlier run.
    pub(crate) training: Option<Training<'a>>,
}

/// What makes the recording.
pub(crate) enum Training<'a> {
    /// A run of the program with these arguments.
    Arguments(&'a [String]),
    /// A shell command that runs the program, named by [`PROGRAM_VARIABLE`].
    Command(&'a str),
}

/// The environment variable that names the recording program to a command.
const PROGRAM_VARIABLE: &str = "SMELT_PROGRAM";

/// The flags of the build that counts, besides `-Cprofile-generate`, and the
/// name its program gives the files it writes (`%p` is the process).
///
/// On Unix the counters live in the mapped file itself (`%c`), so a server that
/// is stopped with a signal leaves its recording too. That mode holds counts
/// only, no recorded values, and where programs are ELF files it needs counters
/// that can move. Windows writes the file when the program ends.
const COUNTING: (&[&str], &str) = if cfg!(windows) {
    (&[], "%p.profraw")
} else if cfg!(target_vendor = "apple") {
    (&["-Cllvm-args=-disable-vp=true"], "%c%p.profraw")
} else {
    (
        &[
            "-Cllvm-args=-disable-vp=true",
            "-Cllvm-args=-runtime-counter-relocation",
        ],
        "%c%p.profraw",
    )
};

/// Builds the emitted crate of `options`' project from a recording, making the
/// recording first unless it is an earlier one. Returns the program built.
pub(crate) fn tune(options: &TuneOptions<'_>) -> CliResult<PathBuf> {
    if options.config.output_kind() == OutputKind::Library {
        return Err("`smelt tune` runs the program to see how it behaves, and a library has none: tune the program that uses it".into());
    }
    let manifest_dir = absolute(options.manifest_path)?
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let crate_dir = resolve_manifest_path(&manifest_dir, options.config.output_target());
    let recording = match options.recording {
        Some(path) => absolute(path)?,
        None => manifest_dir.join(format!(
            "{}.profdata",
            options.config.generated_crate_name()
        )),
    };
    let work = crate_dir.join("target").join("smelt-tune");
    let toolchain = Toolchain::of(&crate_dir)?;
    if let Some(training) = &options.training {
        record(
            training,
            &toolchain,
            &crate_dir,
            &work.join("counts"),
            &recording,
        )?;
    }
    let bytes = fs::read(&recording).map_err(|error| {
        format!(
            "cannot read the recording {}: {error}; `smelt tune` without `--recorded` makes it",
            recording.display()
        )
    })?;
    // Cargo does not watch the recording, only the flags: a name made from its
    // content rebuilds the program when the recording is another one.
    fs::create_dir_all(&work)?;
    let named = work.join(format!("{}.profdata", hex::encode(Sha256::digest(&bytes))));
    fs::write(&named, bytes)?;
    if let Some(reason) = toolchain.refusal(&crate_dir, &named, &work)? {
        writeln!(
            io::stderr().lock(),
            "warning: the compiler cannot read the recording {}, so the program is built without it; `smelt tune` without `--recorded` makes a new one\n{reason}",
            recording.display()
        )?;
        return toolchain.build(&crate_dir, &[]);
    }
    toolchain.build(
        &crate_dir,
        &[
            format!("-Cprofile-use={}", named.display()),
            "-Cllvm-args=-no-pgo-warn-mismatch".to_owned(),
        ],
    )
}

/// Builds the crate in `crate_dir` so that it counts into the folder `counts`,
/// runs it as `training` says, and writes what it counted to `recording`.
fn record(
    training: &Training<'_>,
    toolchain: &Toolchain,
    crate_dir: &Path,
    counts: &Path,
    recording: &Path,
) -> CliResult<()> {
    // Asked first: without it the build and the run would be for nothing.
    let profdata = toolchain.profdata()?;
    if counts.exists() {
        fs::remove_dir_all(counts)?;
    }
    fs::create_dir_all(counts)?;
    let (counting_flags, file_name) = COUNTING;
    let mut flags = vec![format!("-Cprofile-generate={}", counts.display())];
    flags.extend(counting_flags.iter().map(|flag| (*flag).to_owned()));
    let program = toolchain.build(crate_dir, &flags)?;
    let mut run = match training {
        Training::Arguments(arguments) => {
            let mut command = Command::new(&program);
            command.args(*arguments);
            command
        }
        Training::Command(line) => shell(line),
    };
    let status = run
        .env(PROGRAM_VARIABLE, &program)
        .env("LLVM_PROFILE_FILE", counts.join(file_name))
        .status()?;
    if !status.success() {
        return Err(format!("the run to record ended with {status}; nothing was recorded").into());
    }
    if fs::read_dir(counts)?.next().is_none() {
        return Err(format!(
            "nothing was recorded: the command has to run the program `${PROGRAM_VARIABLE}` names"
        )
        .into());
    }
    merge(&profdata, counts, recording)
}

/// The command that gives `line` to the system's shell.
fn shell(line: &str) -> Command {
    let (program, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    let mut command = Command::new(program);
    command.args([flag, line]);
    command
}

/// Merges the files of `counts` into `recording`, which is replaced only by a
/// complete one.
fn merge(profdata: &Path, counts: &Path, recording: &Path) -> CliResult<()> {
    let merged = counts.join("merged.profdata");
    let output = Command::new(profdata)
        .arg("merge")
        .arg("-o")
        .arg(&merged)
        .arg(counts)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "`llvm-profdata` could not read what the run recorded:\n{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    fs::copy(&merged, recording).map_err(|error| {
        format!(
            "cannot write the recording {}: {error}",
            recording.display()
        )
    })?;
    Ok(())
}

/// The compiler Cargo runs.
fn compiler() -> OsString {
    env::var_os("RUSTC").unwrap_or_else(|| "rustc".into())
}

/// The Rust toolchain that builds one generated crate.
struct Toolchain {
    /// The target `rustc` builds for by default.
    host: String,
    /// Where the toolchain keeps its LLVM tools.
    tools: PathBuf,
}

impl Toolchain {
    /// The toolchain `cargo` uses in `crate_dir`, which decides it.
    fn of(crate_dir: &Path) -> CliResult<Self> {
        let ask = |arguments: &[&str]| -> CliResult<String> {
            let output = Command::new(compiler())
                .args(arguments)
                .current_dir(crate_dir)
                .output()
                .map_err(|error| format!("cannot run `rustc`: {error}"))?;
            if !output.status.success() {
                return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
            }
            Ok(String::from_utf8(output.stdout)?)
        };
        let version = ask(&["-vV"])?;
        let host = version
            .lines()
            .find_map(|line| line.strip_prefix("host: "))
            .ok_or("`rustc -vV` names no host")?
            .to_owned();
        let libraries = PathBuf::from(ask(&["--print", "target-libdir"])?.trim());
        Ok(Self {
            host,
            tools: libraries.with_file_name("bin"),
        })
    }

    /// The `llvm-profdata` of this toolchain, or the one on `PATH`, which a Rust
    /// that rustup did not install needs.
    fn profdata(&self) -> CliResult<PathBuf> {
        let name = format!("llvm-profdata{}", env::consts::EXE_SUFFIX);
        let own = self.tools.join(&name);
        if own.is_file() {
            return Ok(own);
        }
        smelt_specialize::prereq::locate_executable(&name, &[]).ok_or_else(|| {
            "`smelt tune` needs `llvm-profdata`, which comes with Rust's `llvm-tools` component: run `rustup component add llvm-tools`".into()
        })
    }

    /// What the compiler says of the file `recording` when it cannot read it, or
    /// `None` if it can.
    ///
    /// Up to Rust 1.100 a build goes on without such a file, and from 1.101 it
    /// fails. So the compiler is asked with an empty program first: it opens the
    /// file when it makes machine code, whatever the program is.
    fn refusal(
        &self,
        crate_dir: &Path,
        recording: &Path,
        work: &Path,
    ) -> CliResult<Option<String>> {
        let output = Command::new(compiler())
            .args(["--crate-name=probe", "--crate-type=lib", "--emit=obj"])
            .args(["--target", &self.host])
            .arg(format!("-Cprofile-use={}", recording.display()))
            .arg("-o")
            .arg(work.join("probe.o"))
            .arg("-")
            .current_dir(crate_dir)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("cannot run `rustc`: {error}"))?;
        let said = String::from_utf8_lossy(&output.stderr);
        let names_it = said.contains(&recording.display().to_string());
        Ok((names_it || !output.status.success()).then(|| said.trim().to_owned()))
    }

    /// Builds the release program of the crate in `crate_dir` with `flags`
    /// beside the ones it already gets, and returns its path.
    ///
    /// Naming the target keeps `flags` from the build scripts and the macros.
    fn build(&self, crate_dir: &Path, flags: &[String]) -> CliResult<PathBuf> {
        let mut command = Command::new("cargo");
        command
            .args([
                "build",
                "--release",
                "--message-format=json-render-diagnostics",
            ])
            .args(["--target", &self.host])
            .current_dir(crate_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        // Flags in the environment replace every configured one, so there the
        // new ones join them; otherwise Cargo joins them to `.cargo/config.toml`.
        if let Some(given) = environment_flags(
            env::var_os("CARGO_ENCODED_RUSTFLAGS"),
            env::var("RUSTFLAGS").ok().as_deref(),
        ) {
            let mut all = given;
            for flag in flags {
                if !all.is_empty() {
                    all.push("\u{1f}");
                }
                all.push(flag);
            }
            command.env("CARGO_ENCODED_RUSTFLAGS", all);
        } else {
            let list = toml::Value::from(flags.to_vec());
            command
                .arg("--config")
                .arg(format!("target.'cfg(all())'.rustflags={list}"));
        }
        let output = command
            .output()
            .map_err(|error| format!("cannot run `cargo`: {error}"))?;
        if !output.status.success() {
            return Err("the generated crate failed to build".into());
        }
        built_program(&String::from_utf8_lossy(&output.stdout))
            .ok_or_else(|| io::Error::other("cargo named no program").into())
    }
}

/// The compiler flags the environment sets, in the form of
/// `CARGO_ENCODED_RUSTFLAGS`, or `None` when it sets none.
fn environment_flags(encoded: Option<OsString>, plain: Option<&str>) -> Option<OsString> {
    encoded.or_else(|| {
        plain.map(|flags| {
            flags
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("\u{1f}")
                .into()
        })
    })
}

/// The last executable Cargo's JSON `messages` report.
fn built_program(messages: &str) -> Option<PathBuf> {
    messages
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|message| message.get("executable")?.as_str().map(PathBuf::from))
        .next_back()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{built_program, environment_flags};

    /// Flags of the environment are kept whichever variable holds them, and
    /// without any Cargo's configuration is left to apply.
    #[test]
    fn environment_flags_are_kept() {
        assert_eq!(environment_flags(None, None), None);
        assert_eq!(
            environment_flags(None, Some("-Awarnings  -Cdebuginfo=1")),
            Some("-Awarnings\u{1f}-Cdebuginfo=1".into())
        );
        assert_eq!(
            environment_flags(Some("-Ca=b c".into()), Some("-Awarnings")),
            Some("-Ca=b c".into())
        );
    }

    /// Libraries and build scripts report no executable of their own kind; the
    /// program is the last one reported.
    #[test]
    fn the_program_is_the_last_executable() {
        let messages = concat!(
            "{\"reason\":\"compiler-artifact\",\"executable\":null}\n",
            "{\"reason\":\"compiler-artifact\",\"executable\":\"/t/app\"}\n",
            "{\"reason\":\"build-finished\",\"success\":true}\n",
        );
        assert_eq!(built_program(messages), Some(PathBuf::from("/t/app")));
        assert_eq!(built_program("not json\n"), None);
    }
}
