//! Taking programs through Smelt, rustc and Node.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use smelt_codegen_rust::{
    CrateKind, EmitOptions, PlannedMir, emit_crate, settle_class_receivers, with_facts_of,
};
use smelt_frontend_ts::{FrontendOptions, HirCtx, SourceTrust, to_hir_with_options};
use smelt_hir::FileId;
use smelt_mir::{Mir, opt};
use smelt_ts_types::{SourceInput, TsDiagnosticCategory, TsTypeFacts, analyze};

use crate::{
    harness::{NO_WARNINGS, SharedTarget, nested_rustc, output_until},
    render::ONLY,
};

/// The package every generated binary is built in.
const PACKAGE: &str = "smelt-random-programs";

/// How long the programs of one binary may run. They end within milliseconds.
const RUN_LIMIT: Duration = Duration::from_secs(5);

/// A TypeScript file: its path in the checked program, and its text.
#[derive(Debug, Clone)]
pub(crate) struct Source {
    /// The path the checker's facts are keyed by. It is absolute, as the
    /// compiler's own are: the checker names the file a type is declared in by
    /// its absolute path, and a type of a file under another name has no name.
    pub(crate) path: String,
    /// The text.
    pub(crate) text: String,
}

impl Source {
    /// `text` as the file called `name`.
    pub(crate) fn new(name: &str, text: String) -> Self {
        Self {
            path: format!("/src/{name}.ts"),
            text,
        }
    }
}

/// The TypeScript checker's facts about `sources`, and what it rejects in them:
/// the path of a file and an error in it.
///
/// Every file is made a module, so files that declare the same names do not
/// meet.
pub(crate) fn check(sources: &[Source]) -> (TsTypeFacts, Vec<(String, String)>) {
    let inputs = sources
        .iter()
        .map(|source| SourceInput::new(&source.path, format!("{}export {{}};\n", source.text)))
        .collect();
    let facts = analyze(inputs).expect("the checker runs");
    let errors = facts
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.category == TsDiagnosticCategory::Error)
        .map(|diagnostic| {
            let file = diagnostic.file.as_deref().unwrap_or("<program>");
            let start = diagnostic
                .start
                .map_or(0, |start| usize::try_from(start).unwrap_or_default());
            let source = sources.iter().find(|source| file.ends_with(&source.path));
            let line = source
                .and_then(|source| {
                    let number = source.text.get(..start)?.lines().count();
                    source.text.lines().nth(number.saturating_sub(1))
                })
                .unwrap_or_default();
            let path = source.map_or(file, |source| source.path.as_str());
            let message = format!("TS{} {}: {line}", diagnostic.code, diagnostic.message);
            (path.to_owned(), message)
        })
        .collect();
    (facts, errors)
}

/// Lowers `source` to MIR no pass has run on, a second time where the program tells
/// something its types do not, as the compiler does; the error is Smelt's diagnostic,
/// with names and numbers left out so equal causes read equal.
pub(crate) fn lower(source: &Source, facts: &TsTypeFacts) -> Result<Mir, String> {
    let mut ctx = HirCtx::new();
    let options = FrontendOptions {
        ts_facts: Some(facts),
        trust: SourceTrust::Checked,
        ..FrontendOptions::default()
    };
    let text = format!("{}export {{}};\n", source.text);
    to_hir_with_options(&text, FileId(0), &source.path, &mut ctx, options).map_err(|errors| {
        errors.first().map_or_else(String::new, |error| {
            format!("{}: {}", error.code, normalized(&error.message))
        })
    })?;
    let lowered = |krate: &smelt_hir::Crate| {
        smelt_mir::lower_hir(krate).map_err(|errors| {
            let message = errors.first().map_or("", |error| error.message.as_str());
            format!("MIR lowering: {}", normalized(message))
        })
    };
    let first = PlannedMir::from(lowered(&ctx.krate)?);
    let mut mir = match with_facts_of(&ctx.krate, &first) {
        Some(told) => lowered(&told)?,
        None => first.into_mir(),
    };
    settle_class_receivers(&mut mir);
    Ok(mir)
}

/// `message` with every run of digits replaced by `#`.
fn normalized(message: &str) -> String {
    let mut out = String::new();
    for ch in message.chars() {
        if !ch.is_ascii_digit() {
            out.push(ch);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
    out
}

/// `mir` after the whole pipeline, exactly as the compiler runs it.
pub(crate) fn optimized(mir: &Mir) -> Result<Mir, String> {
    let mut optimized = mir.clone();
    opt::try_optimize(&mut optimized).map_err(|error| error.to_string())?;
    Ok(optimized)
}

/// `mir` after at most `limit` changes by optional passes, and those passes.
pub(crate) fn optimized_up_to(mir: &Mir, limit: usize) -> Result<(Mir, Vec<&'static str>), String> {
    let mut optimized = mir.clone();
    let applied =
        opt::try_optimize_limited(&mut optimized, limit).map_err(|error| error.to_string())?;
    Ok((optimized, applied))
}

/// An error rustc reported in one binary.
#[derive(Debug, Clone)]
pub(crate) struct RustError {
    /// The generated line it points at.
    pub(crate) line: usize,
    /// What rustc printed.
    pub(crate) text: String,
}

/// One generated crate, a binary per program file.
pub(crate) struct Built {
    /// The directory the executables are in, held while they run.
    target: SharedTarget,
    /// The generated Rust of each binary.
    sources: BTreeMap<String, String>,
    /// The errors of each binary that did not compile.
    errors: HashMap<String, Vec<RustError>>,
    /// The crate; removed last.
    _root: tempfile::TempDir,
}

impl Built {
    /// Emits each `(name, mir)` as the binary `name` and compiles them all in
    /// one cargo invocation.
    pub(crate) fn new(programs: &[(String, Mir)]) -> Result<Self, String> {
        let root = tempfile::tempdir().expect("create a temporary directory");
        let binaries = root.path().join("src/bin");
        std::fs::create_dir_all(&binaries).expect("create the crate");
        let mut dependencies = BTreeMap::new();
        let mut sources = BTreeMap::new();
        for (name, mir) in programs {
            let emitted = root.path().join("emitted").join(name);
            let options = EmitOptions::new(PACKAGE).with_crate_kind(CrateKind::Program);
            emit_crate(mir, &emitted, &options).map_err(|error| error.to_string())?;
            let read = |path: &str| std::fs::read_to_string(emitted.join(path));
            let source = read("src/main.rs").expect("read the emitted program");
            std::fs::write(binaries.join(format!("{name}.rs")), &source).expect("write a binary");
            // The AVX2 flags and the check that goes with them, the same for each.
            for (from, to) in [
                (".cargo/config.toml", ".cargo/config.toml"),
                ("src/smelt_avx2_check.rs", "src/bin/smelt_avx2_check/mod.rs"),
            ] {
                let to = root.path().join(to);
                std::fs::create_dir_all(to.parent().expect("a folder")).expect("create a folder");
                std::fs::write(to, read(from).expect("read an AVX2 file")).expect("write it");
            }
            sources.insert(name.clone(), source);
            merge_dependencies(
                &mut dependencies,
                &read("Cargo.toml").expect("read the emitted manifest"),
            );
        }
        std::fs::remove_dir_all(root.path().join("emitted")).expect("remove the emitted crates");
        let mut manifest = format!(
            "[workspace]\n\n[package]\nname = \"{PACKAGE}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n"
        );
        for (name, requirement) in dependencies {
            let _ = writeln!(manifest, "{name} = {requirement}");
        }
        std::fs::write(root.path().join("Cargo.toml"), manifest).expect("write the manifest");
        let target = SharedTarget::acquire(root.path());
        let errors = compile(root.path(), target.dir());
        Ok(Self {
            target,
            sources,
            errors,
            _root: root,
        })
    }

    /// The errors of the binary `name`; empty when it compiled.
    pub(crate) fn errors(&self, name: &str) -> &[RustError] {
        self.errors.get(name).map_or(&[], Vec::as_slice)
    }

    /// The generated Rust of the binary `name`.
    pub(crate) fn source(&self, name: &str) -> &str {
        self.sources.get(name).map_or("", String::as_str)
    }

    /// What the program `only` of the binary `name` printed, or each of them.
    pub(crate) fn run(&self, name: &str, only: Option<&str>) -> Transcript {
        let executable = self.target.dir().join("debug").join(name);
        let mut command = Command::new(executable);
        command.env("TZ", "UTC").env(ONLY, only.unwrap_or_default());
        Transcript::of(&mut command)
    }
}

/// What the binary `name` of `built` prints, as it is.
pub(crate) fn printed(built: &Built, name: &str) -> String {
    let mut command = Command::new(built.target.dir().join("debug").join(name));
    command.env("TZ", "UTC").env(ONLY, "");
    let (_, stdout, stderr) = output_until(&mut command, RUN_LIMIT);
    format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    )
}

/// Adds the `[dependencies]` of `manifest`, keeping of two requirements on one
/// crate the longer, which names more features.
fn merge_dependencies(into: &mut BTreeMap<String, String>, manifest: &str) {
    let lines = manifest
        .lines()
        .skip_while(|line| line.trim() != "[dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['));
    for (name, requirement) in lines.filter_map(|line| line.split_once(" = ")) {
        let kept = into.entry(name.to_owned()).or_default();
        if kept.len() < requirement.len() {
            requirement.clone_into(kept);
        }
    }
}

/// Compiles every binary of the crate in `root`, returning the errors of those
/// that do not compile.
fn compile(root: &Path, target: &Path) -> HashMap<String, Vec<RustError>> {
    let output = Command::new(env!("CARGO"))
        .args(["build", "--keep-going", "--bins", "--message-format=json"])
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", target)
        .env("RUSTC", nested_rustc())
        .args(NO_WARNINGS)
        .current_dir(root)
        .output()
        .expect("spawn cargo build");
    let mut errors: HashMap<String, Vec<RustError>> = HashMap::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let field = |pointer: &str| record.pointer(pointer).and_then(serde_json::Value::as_str);
        if field("/message/level") != Some("error") {
            continue;
        }
        let line = record
            .pointer("/message/spans/0/line_start")
            .and_then(serde_json::Value::as_u64)
            .and_then(|number| usize::try_from(number).ok())
            .unwrap_or_default();
        errors
            .entry(field("/target/name").unwrap_or_default().to_owned())
            .or_default()
            .push(RustError {
                line,
                text: field("/message/rendered").unwrap_or_default().to_owned(),
            });
    }
    assert!(
        output.status.success() || !errors.is_empty(),
        "cargo failed without a compile error:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    errors
}

/// The output of a run, split into the programs that printed it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Transcript {
    /// Each program's entry name and output, in the order they ran.
    sections: Vec<(String, String)>,
    /// How the run ended when it was not at the end of the last program.
    stopped: Option<String>,
}

impl Transcript {
    /// Runs `command` and splits what it prints.
    fn of(command: &mut Command) -> Self {
        let (status, stdout, stderr) = output_until(command, RUN_LIMIT);
        let mut transcript = Self::default();
        let mut ended = false;
        for line in String::from_utf8_lossy(&stdout).lines() {
            if line == "#end" {
                ended = true;
            } else if let Some(entry) = line.strip_prefix('#') {
                transcript.sections.push((entry.to_owned(), String::new()));
            } else if let Some((_, text)) = transcript.sections.last_mut() {
                text.push_str(line);
                text.push('\n');
            }
        }
        if !ended {
            let how = status.map_or_else(
                || format!("killed after {}s", RUN_LIMIT.as_secs()),
                |status| status.to_string(),
            );
            let stderr = String::from_utf8_lossy(&stderr);
            transcript.stopped = Some(format!("{how}: {}", stderr.trim()));
        }
        transcript
    }

    /// The output of the program `entry`, with how the run stopped when it
    /// stopped there; `None` when it never started.
    pub(crate) fn section(&self, entry: &str) -> Option<String> {
        let (last, _) = self.sections.last()?;
        let (_, text) = self.sections.iter().find(|(name, _)| name == entry)?;
        Some(match &self.stopped {
            Some(reason) if last == entry => format!("{text}[stopped: {reason}]\n"),
            _ => text.clone(),
        })
    }

    /// Why the run did not reach its end, and the program it stopped in.
    pub(crate) fn stopped(&self) -> Option<(Option<&str>, &str)> {
        let reason = self.stopped.as_deref()?;
        Some((self.sections.last().map(|(name, _)| name.as_str()), reason))
    }
}

/// What the programs of `text` print under Node.
pub(crate) fn run_in_node(text: &str) -> Transcript {
    let root = tempfile::tempdir().expect("create a temporary directory");
    let file: PathBuf = root.path().join("main.ts");
    std::fs::write(&file, text).expect("write the program");
    let mut command = Command::new("node");
    // Not `--experimental-transform-types`: it prints the program anew, and
    // turns `~(-(0 / 0))` into `~-0 / 0`.
    command
        .args(["--experimental-strip-types", "--no-warnings"])
        .arg(&file)
        .env("TZ", "UTC")
        .env_remove(ONLY)
        .env_remove("NODE_OPTIONS");
    let transcript = Transcript::of(&mut command);
    assert!(
        transcript.stopped.is_none(),
        "a generated program does not end under Node, so the generator is wrong: {:?}\n{text}",
        transcript.stopped()
    );
    transcript
}
