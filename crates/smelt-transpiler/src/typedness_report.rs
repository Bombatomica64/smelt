//! `smelt typedness-report` — a positive typedness ratchet.
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631),
//! `test/aot/typedness/run-typedness.ts` and `typedness.ts`: one record per
//! program saying how much of it is typed, kept in a checked-in baseline, and
//! a program may never become less typed than its record. Where Bun counts
//! "places" and "reads" that have a type that says something, Smelt counts —
//! on optimized MIR, through the Rust emitter's own type rendering (see
//! `smelt_codegen_rust::measure_typedness`) — values, property reads and calls,
//! each concrete, generic or erased.
//!
//! # Inputs
//!
//! Each path given on the command line is one of:
//! - a `smelt-typedness.json` sidecar (written by `smelt build` next to the
//!   generated `src/`), or a directory holding one (directly, or as the parent
//!   of a scanned `src/`): every file in it is a program;
//! - a manifest (any `.toml` file, `Smelt.toml` or another name such as
//!   `Smelt-routers.toml`): lowered in-process, every source file is a
//!   program (no Rust is generated or compiled);
//! - a `.ts`/`.mts`/`.cts`/`.py` source file: lowered in-process with its local
//!   imports and its definition-time code run as a build runs it
//!   ([`crate::specialization`]), the whole crate is one program named by the
//!   path as given. This
//!   is how the examples corpus (`examples/typescript/end-to-end/*/input.ts`)
//!   is measured without a Rust build.
//!
//! `--call-attribution` lowers the same inputs and explains their calls one by
//! one instead ([`crate::call_attribution_report`]).
//!
//! Any other extension is an error, and so is an input that fails to lower:
//! the report stops and names the input, rather than recording a program it
//! could not measure. (An old report recorded such a program as `null` with
//! no message and exit 0, so a new example that never lowered could enter a
//! baseline unjudged.)
//!
//! # The ratchet
//!
//! A program is *no less typed* than its baseline record when, for every kind
//! (values, reads, calls), its erased count did not rise. The corpus total is
//! judged the same way. A program with no baseline record is not judged; a
//! baseline program that was not measured at all is a regression: a program that vanished
//! from the inputs left the ratchet without anyone deciding it should. With
//! `--update-baseline`, the baseline is rewritten taking each program's new
//! record only when it is no less typed, so a record whose erased count rose
//! can never be snapshotted silently, and a vanished program keeps its record.
//! A program that is gone on purpose is named with `--retire-program`, which
//! stops judging it and, with `--update-baseline`, removes its record.
//!
//! The typed share `(concrete + generic) / total` is still reported, but it no
//! longer judges. Old requirement (Bun's `isNoLessTyped`): erased may not rise
//! *and* the typed share may not fall. New requirement: erased may not rise.
//! Why: the counts are per MIR entry, so an optimization that removes redundant
//! concrete temporaries (e.g. `%t = rv; %x = move %t` becoming `%x = rv`)
//! lowers the share while the program's types are unchanged or better. The
//! north-star quantity is how many values, reads and calls end up erased in the
//! generated Rust; removing typed values that the emitted crate no longer
//! contains is not a typing regression, and judging the share would block it.
//! A value that loses its type moves to erased and is still caught.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use smelt_codegen_rust::{KindCounts, TypednessCounts};
use smelt_frontend_ts::project_relative;

use crate::{
    CliResult,
    config::Config,
    config_parser,
    file_sections::{FileKind, Groups, SourceFiles, source_files},
    lowering::{self, LoweredCrate},
    report::{self, GatedOutcome, ReportFormat, Schema, SchemaVersion, push_fmt},
};

/// File name of the sidecar `smelt build` writes next to the generated `src/`.
pub(crate) const SIDECAR_FILE_NAME: &str = "smelt-typedness.json";

/// One program's record: its counts. A program that fails to lower stops the
/// report (see the module docs, "Inputs"), so every record was measured.
pub(crate) type ProgramRecord = TypednessCounts;

/// A program's name in a report: a `/`-separated path with no `.` component,
/// and `..` folded where it can be, so `./x.ts`, `x.ts` and `a/../x.ts` are one
/// program, however the command line or a baseline spelled it.
///
/// Only [`Self::new`] builds one, and deserializing goes through it, so a
/// baseline written with another spelling still matches.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "String")]
pub(crate) struct ProgramKey(String);

impl From<String> for ProgramKey {
    fn from(path: String) -> Self {
        Self::new(&path)
    }
}

impl ProgramKey {
    /// The key of the program at `path`.
    pub(crate) fn new(path: &str) -> Self {
        let absolute = path.starts_with('/');
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split(['/', '\\']) {
            match part {
                "" | "." => {}
                ".." if parts.last().is_some_and(|last| *last != "..") => {
                    parts.pop();
                }
                other => parts.push(other),
            }
        }
        let joined = parts.join("/");
        Self(if absolute {
            format!("/{joined}")
        } else {
            joined
        })
    }

    /// The key as text.
    #[cfg(test)]
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::borrow::Borrow<str> for ProgramKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ProgramKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Programs by key; two spellings of one program are an error, never an
/// overwrite.
pub(crate) type Programs = BTreeMap<ProgramKey, ProgramRecord>;

/// Add `added` to `programs`.
///
/// # Errors
///
/// When a program of `added` is already in `programs` (the same program given
/// twice, perhaps spelled two ways): one record would silently replace the other.
fn merge_programs(programs: &mut Programs, added: Programs) -> Result<(), String> {
    for (program, record) in added {
        if programs.contains_key(&program) {
            return Err(format!(
                "program `{program}` is measured twice; each program may be given once"
            ));
        }
        programs.insert(program, record);
    }
    Ok(())
}

/// Deserialize a report's programs, normalizing every key ([`ProgramKey::new`])
/// and refusing two spellings of one program.
fn unique_programs<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Programs, D::Error> {
    let spelled = BTreeMap::<String, ProgramRecord>::deserialize(deserializer)?;
    let mut programs = Programs::new();
    for (spelling, record) in spelled {
        merge_programs(
            &mut programs,
            BTreeMap::from([(ProgramKey::new(&spelling), record)]),
        )
        .map_err(serde::de::Error::custom)?;
    }
    Ok(programs)
}

/// A typedness report: the corpus total and every program's record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TypednessReport {
    /// Format version; reading another is an error.
    pub(crate) version: SchemaVersion<Self>,
    /// Sum over every measured program.
    pub(crate) total: TypednessCounts,
    /// The programs that are test files ([`crate::file_sections`]), the rest
    /// being library files. Absent from a report written before builds recorded
    /// it; never judged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) test_files: Option<BTreeSet<ProgramKey>>,
    /// Per-program records, by name.
    #[serde(deserialize_with = "unique_programs")]
    pub(crate) programs: Programs,
}

impl Schema for TypednessReport {
    const NAME: &'static str = "typedness report";
    const VERSION: u32 = 1;
}

impl TypednessReport {
    /// Build a report from program records, computing the total. `test_files`
    /// names the test files, or is `None` when the records do not say.
    pub(crate) fn from_programs(
        programs: Programs,
        test_files: Option<BTreeSet<ProgramKey>>,
    ) -> Self {
        let mut total = TypednessCounts::default();
        for counts in programs.values() {
            total.merge(*counts);
        }
        Self {
            version: SchemaVersion::CURRENT,
            total,
            test_files,
            programs,
        }
    }

    /// The kind of the file `program` is, when the report records it.
    fn kind_of(&self, program: &ProgramKey) -> Option<FileKind> {
        self.test_files.as_ref().map(|tests| {
            if tests.contains(program) {
                FileKind::Test
            } else {
                FileKind::Library
            }
        })
    }
}

/// The programs of `files` that are test files.
pub(crate) fn test_programs(files: &SourceFiles) -> BTreeSet<ProgramKey> {
    files
        .iter()
        .filter(|(_, kind)| **kind == FileKind::Test)
        .map(|(file, _)| ProgramKey::new(file))
        .collect()
}

/// Options for one report run.
pub(crate) struct TypednessReportOptions<'a> {
    /// Inputs; see the module docs.
    pub(crate) paths: &'a [PathBuf],
    /// Command-line defines, over a manifest's.
    pub(crate) defines: &'a [(String, String)],
    /// Output format.
    pub(crate) format: ReportFormat,
    /// Baseline to compare against.
    pub(crate) baseline: Option<PathBuf>,
    /// Rewrite the baseline with every record that is no less typed.
    pub(crate) update_baseline: bool,
    /// Baseline programs that are gone on purpose.
    pub(crate) retired: &'a [String],
    /// `--group NAME=GLOB` divisions of the library and test files.
    pub(crate) groups: &'a [(String, String)],
}

/// One thing that got less typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Worsening {
    /// Program name, or `<total>`.
    pub(crate) program: String,
    /// What got worse.
    pub(crate) detail: String,
}

/// Stack size for each worker thread measuring an input in parallel.
///
/// Matches the main CLI thread's generous stack budget for deeply nested
/// lowering/emission recursion; untouched virtual pages consume no RAM.
const WORKER_STACK_BYTES: usize = 128 * 1024 * 1024;

/// Maximum worker threads used when measuring multiple input paths in parallel.
const MAX_PARALLEL_WORKERS: usize = 8;

/// Measures every path in `paths`, running in parallel when multiple paths are
/// given while preserving input order for deterministic merging and errors.
fn measure_inputs(
    paths: &[PathBuf],
    defines: &[(String, String)],
) -> CliResult<Vec<TypednessReport>> {
    if paths.len() <= 1 {
        return paths
            .iter()
            .map(|path| measure_input(path, defines))
            .collect();
    }
    let configured = std::env::var("SMELT_TYPEDNESS_JOBS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|count| *count > 0);
    let workers = configured
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
        .clamp(1, MAX_PARALLEL_WORKERS)
        .min(paths.len());
    if workers <= 1 {
        return paths
            .iter()
            .map(|path| measure_input(path, defines))
            .collect();
    }
    let next = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<Result<TypednessReport, String>>>> =
        (0..paths.len()).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| -> CliResult<()> {
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            let next_ref = &next;
            let results_ref = &results;
            let handle = std::thread::Builder::new()
                .name(format!("typedness-{worker}"))
                .stack_size(WORKER_STACK_BYTES)
                .spawn_scoped(scope, move || {
                    loop {
                        let index = next_ref.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(index) else {
                            break;
                        };
                        let outcome =
                            measure_input(path, defines).map_err(|error| error.to_string());
                        if let Some(slot) = results_ref.get(index)
                            && let Ok(mut guard) = slot.lock()
                        {
                            *guard = Some(outcome);
                        }
                    }
                })
                .map_err(|error| format!("failed to spawn typedness worker: {error}"))?;
            handles.push(handle);
        }
        for handle in handles {
            handle
                .join()
                .map_err(|panic| format!("typedness worker panicked: {panic:?}"))?;
        }
        Ok(())
    })?;

    let mut ordered = Vec::with_capacity(paths.len());
    for slot in results {
        let outcome = slot
            .into_inner()
            .map_err(|poisoned| format!("typedness result lock poisoned: {poisoned}"))?
            .ok_or_else(|| "typedness worker dropped an input".to_owned())?;
        ordered.push(outcome?);
    }
    Ok(ordered)
}

/// Run a report: measure, compare, optionally update the baseline, render.
pub(crate) fn typedness_report(options: &TypednessReportOptions<'_>) -> CliResult<GatedOutcome> {
    let mut programs = Programs::new();
    let mut test_files = Some(BTreeSet::new());
    for input in measure_inputs(options.paths, options.defines)? {
        merge_programs(&mut programs, input.programs)?;
        // One input that does not say which files are tests leaves it unknown.
        test_files = test_files.zip(input.test_files).map(|(mut all, added)| {
            all.extend(added);
            all
        });
    }
    let measured = TypednessReport::from_programs(programs, test_files);
    let sections = section_rows(&measured, options.groups)?;
    let baseline = match &options.baseline {
        Some(path) if path.is_file() => Some(report::load_json::<TypednessReport>(path, "")?),
        Some(path) if !options.update_baseline => {
            return Err(format!("baseline `{}` does not exist", path.display()).into());
        }
        _ => None,
    };
    let worsened = baseline
        .as_ref()
        .map_or_default(|baseline| compare(&measured, baseline, options.retired));
    if options.update_baseline
        && let Some(path) = &options.baseline
    {
        let updated = updated_baseline(&measured, baseline.as_ref(), options.retired);
        write_report_if_changed(path, &updated)?;
    }
    let rendered = match options.format {
        ReportFormat::Json => render_json(&measured)?,
        ReportFormat::Markdown => {
            render_markdown(&measured, sections.as_deref(), baseline.as_ref(), &worsened)
        }
    };
    Ok(GatedOutcome {
        rendered,
        regression: regression_message(&worsened),
    })
}

/// What an input path names; see the module docs, "Inputs".
pub(crate) enum Input {
    /// A sidecar already written, at this path.
    Sidecar(PathBuf),
    /// A manifest to lower.
    Manifest,
    /// A source program to lower.
    Source,
}

/// What `path` names.
///
/// # Errors
///
/// When it is a directory holding no sidecar.
pub(crate) fn input_of(path: &Path) -> Result<Input, String> {
    if path.is_dir() {
        return std::iter::once(path.join(SIDECAR_FILE_NAME))
            .chain(path.parent().map(|parent| parent.join(SIDECAR_FILE_NAME)))
            .find(|candidate| candidate.is_file())
            .map(Input::Sidecar)
            .ok_or_else(|| format!("`{}` holds no `{SIDECAR_FILE_NAME}`", path.display()));
    }
    let has_extension = |wanted: &str| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
    };
    Ok(if has_extension("json") {
        Input::Sidecar(path.to_path_buf())
    } else if has_extension("toml") {
        Input::Manifest
    } else {
        Input::Source
    })
}

/// Read a sidecar.
pub(crate) fn load_sidecar(path: &Path) -> Result<TypednessReport, String> {
    report::load_json(path, "")
}

/// Measure one input path.
fn measure_input(path: &Path, defines: &[(String, String)]) -> CliResult<TypednessReport> {
    let name = path.to_string_lossy().replace('\\', "/");
    match input_of(path)? {
        Input::Sidecar(sidecar) => Ok(load_sidecar(&sidecar)?),
        Input::Manifest => measure_manifest(path, defines)
            .map_err(|error| format!("cannot measure manifest `{name}`: {error}").into()),
        // A single source program: the whole lowered crate is its record.
        Input::Source => {
            let record = measure_source(&name)
                .map_err(|error| format!("cannot measure `{name}`: {error}"))?;
            // It has no manifest, so no file of it was selected as a test.
            Ok(TypednessReport::from_programs(
                BTreeMap::from([(ProgramKey::new(&name), record)]),
                Some(BTreeSet::new()),
            ))
        }
    }
}

/// Lower one source file in-process with its local imports, as a build does. An unsupported
/// extension and a lowering failure are errors.
pub(crate) fn lower_source(name: &str) -> CliResult<LoweredCrate> {
    lowering::ManifestLowering::for_program(name)?
        .check()?
        .into_measured()
        .lower()
}

/// Lower one source file and measure the whole crate.
fn measure_source(name: &str) -> CliResult<TypednessCounts> {
    let mir = lowering::lower_to_optimized_mir(&lower_source(name)?.krate)?;
    Ok(smelt_codegen_rust::measure_typedness(&mir)?.total())
}

/// Lower a manifest in-process, `defines` over its own.
pub(crate) fn lower_manifest(
    manifest_path: &Path,
    defines: &[(String, String)],
) -> CliResult<(Config, LoweredCrate)> {
    let mut config = config_parser::parse_path(manifest_path)?;
    config.extend_defines(defines.iter().cloned());
    let lowered = lowering::ManifestLowering::for_manifest(&config, manifest_path)?
        .check()?
        .into_measured()
        .lower()?;
    Ok((config, lowered))
}

/// Lower a manifest in-process and measure every source file.
fn measure_manifest(
    manifest_path: &Path,
    defines: &[(String, String)],
) -> CliResult<TypednessReport> {
    let (_, lowered) = lower_manifest(manifest_path, defines)?;
    let mir = lowering::lower_to_optimized_mir(&lowered.krate)?;
    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let files = source_files(&lowered.krate, &lowered.sources, manifest_dir);
    Ok(TypednessReport::from_programs(
        programs_of(&smelt_codegen_rust::measure_typedness(&mir)?, manifest_dir),
        Some(test_programs(&files)),
    ))
}

/// Per-file records of a measurement, keyed by manifest-relative path.
pub(crate) fn programs_of(
    measurement: &smelt_codegen_rust::TypednessMeasurement,
    manifest_dir: &Path,
) -> Programs {
    let mut programs = Programs::new();
    for (file, counts) in &measurement.files {
        // What no source wrote has a name in angle brackets and no path.
        let name = if file.starts_with('<') {
            file.clone()
        } else {
            project_relative(manifest_dir, Path::new(file))
        };
        programs
            .entry(ProgramKey::new(&name))
            .or_default()
            .merge(*counts);
    }
    programs
}

/// The gate's failure message, when any program became less typed.
fn regression_message(worsened: &[Worsening]) -> Option<String> {
    if worsened.is_empty() {
        return None;
    }
    let mut message = format!(
        "typedness regressed: {} program(s)/kind(s) became less typed than the baseline:",
        worsened.len()
    );
    for worsening in worsened {
        push_fmt(
            &mut message,
            format_args!("\n  {}: {}", worsening.program, worsening.detail),
        );
    }
    message.push_str(
        "\nFix the cause: make the program at least as typed again (concrete type, \
         then scoped generic; `SmeltUnknown` only at a real dynamic boundary). \
         Editing the baseline is never the fix, and `--update-baseline` refuses \
         to record a regression.",
    );
    Some(message)
}

/// Serialize a report deterministically (pretty JSON, trailing newline).
fn render_json(report: &TypednessReport) -> CliResult<String> {
    let mut text = serde_json::to_string_pretty(report)?;
    text.push('\n');
    Ok(text)
}

/// Write a report to `path` only when its bytes change.
pub(crate) fn write_report_if_changed(path: &Path, report: &TypednessReport) -> CliResult<()> {
    report::write_if_changed(path, &render_json(report)?)
}

/// The three kinds, by name.
fn kinds(counts: &TypednessCounts) -> [(&'static str, KindCounts); 3] {
    [
        ("values", counts.values),
        ("reads", counts.reads),
        ("calls", counts.calls),
    ]
}

/// Why `now` is less typed than `then`, one line per kind whose erased count
/// rose; empty when `now` is no less typed. The typed share is deliberately
/// not judged (see the module docs, "The ratchet"): a share fall with erased
/// counts flat only means typed entries were removed.
pub(crate) fn worsening(now: &TypednessCounts, then: &TypednessCounts) -> Vec<String> {
    kinds(now)
        .into_iter()
        .zip(kinds(then))
        .filter(|((_, now), (_, then))| now.erased > then.erased)
        .map(|((kind, now), (_, then))| format!("{kind}: erased {} -> {}", then.erased, now.erased))
        .collect()
}

/// Baseline programs absent from `report` and not named in `retired` (in any
/// spelling of their path).
fn vanished<'baseline>(
    report: &TypednessReport,
    baseline: &'baseline TypednessReport,
    retired: &[String],
) -> impl Iterator<Item = (&'baseline ProgramKey, &'baseline ProgramRecord)> {
    let measured = report.programs.keys().collect::<BTreeSet<_>>();
    let retired_keys = retired
        .iter()
        .map(|program| ProgramKey::new(program))
        .collect::<BTreeSet<_>>();
    baseline
        .programs
        .iter()
        .filter(move |(program, _)| !measured.contains(program) && !retired_keys.contains(*program))
}

/// Compare a report with its baseline: every judged program, every baseline
/// program that vanished without being retired, and the total.
pub(crate) fn compare(
    report: &TypednessReport,
    baseline: &TypednessReport,
    retired: &[String],
) -> Vec<Worsening> {
    let mut worsened = Vec::new();
    for (program, _) in vanished(report, baseline, retired) {
        worsened.push(Worsening {
            program: program.to_string(),
            detail: "in the baseline but no longer measured (retire it with --retire-program if \
                     it is gone on purpose)"
                .to_owned(),
        });
    }
    for (program, record) in &report.programs {
        let Some(then) = baseline.programs.get(program) else {
            continue;
        };
        for detail in worsening(record, then) {
            worsened.push(Worsening {
                program: program.to_string(),
                detail,
            });
        }
    }
    for detail in worsening(&report.total, &baseline.total) {
        worsened.push(Worsening {
            program: "<total>".to_owned(),
            detail,
        });
    }
    worsened
}

/// The baseline rewritten with every record that is no less typed (Bun's
/// `AOT_PROGRAMS_UPDATE=1`): a worsened program keeps its old record, a new
/// program gets one, a program no longer measured keeps its record until it is
/// named in `retired`, which alone removes one.
pub(crate) fn updated_baseline(
    report: &TypednessReport,
    baseline: Option<&TypednessReport>,
    retired: &[String],
) -> TypednessReport {
    let mut programs: Programs = report
        .programs
        .iter()
        .map(|(program, record)| {
            let kept = baseline
                .and_then(|baseline| baseline.programs.get(program))
                .filter(|then| !worsening(record, then).is_empty());
            (program.clone(), kept.copied().unwrap_or(*record))
        })
        .collect();
    if let Some(baseline) = baseline {
        programs.extend(
            vanished(report, baseline, retired).map(|(program, record)| (program.clone(), *record)),
        );
    }
    // A kept record keeps its kind; a retired program leaves this list too.
    let test_files = report.test_files.clone().map(|mut tests| {
        tests.extend(
            baseline
                .and_then(|prior| prior.test_files.clone())
                .unwrap_or_default()
                .into_iter()
                .filter(|test| !report.programs.contains_key(test) && programs.contains_key(test)),
        );
        tests
    });
    TypednessReport::from_programs(programs, test_files)
}

/// One row of the library/test table: which files, how many, their counts.
type SectionRow = (String, usize, TypednessCounts);

/// The counts of library files and of test files, whole and by group; `None`
/// when the report does not say which files are tests.
///
/// # Errors
///
/// When `flags` cannot be honoured (see [`Groups::new`]).
fn section_rows(
    report: &TypednessReport,
    flags: &[(String, String)],
) -> Result<Option<Vec<SectionRow>>, String> {
    if report.test_files.is_none() {
        if flags.is_empty() {
            return Ok(None);
        }
        return Err(format!(
            "--group needs a `{SIDECAR_FILE_NAME}` that says which files are tests; rebuild the \
             crate with this smelt"
        ));
    }
    let groups = Groups::new(
        flags,
        report.programs.keys().map(|program| program.0.as_str()),
    )?;
    let rows = groups
        .sections()
        .iter()
        .map(|section| {
            let mut files = 0usize;
            let mut counts = TypednessCounts::default();
            for (program, record) in &report.programs {
                if report
                    .kind_of(program)
                    .is_some_and(|kind| section.covers(&program.0, kind))
                {
                    files = files.saturating_add(1);
                    counts.merge(*record);
                }
            }
            (section.label(), files, counts)
        })
        .collect();
    Ok(Some(rows))
}

/// Render the library/test table: erased counts of each kind's total.
fn render_sections(out: &mut String, rows: &[SectionRow]) {
    push_fmt(out, format_args!("## Library and test files\n\n"));
    push_fmt(
        out,
        format_args!(
            "Test files are the ones the manifest's `test-globs` select. Cells are erased of \
             total.\n\n| Files | Programs | Values | Reads | Calls |\n\
             | --- | ---: | ---: | ---: | ---: |\n"
        ),
    );
    for (label, files, counts) in rows {
        push_fmt(out, format_args!("| {label} | {files} |"));
        for (_, kind) in kinds(counts) {
            push_fmt(
                out,
                format_args!(
                    " {} of {} ({}) |",
                    kind.erased,
                    kind.total(),
                    report::truncated_share(kind.erased, kind.total())
                ),
            );
        }
        out.push('\n');
    }
    out.push('\n');
}

/// Typed share as a percentage with one decimal, `-` for an empty kind.
fn share(counts: KindCounts) -> String {
    report::truncated_share(counts.typed(), counts.total())
}

/// Render the Markdown report.
fn render_markdown(
    report: &TypednessReport,
    sections: Option<&[SectionRow]>,
    baseline: Option<&TypednessReport>,
    worsened: &[Worsening],
) -> String {
    let mut out = String::new();
    push_fmt(&mut out, format_args!("# Typedness report\n"));
    out.push('\n');
    push_fmt(
        &mut out,
        format_args!("- Programs: {}\n", report.programs.len()),
    );
    out.push('\n');
    push_fmt(
        &mut out,
        format_args!("| Kind | Concrete | Generic | Erased | Typed share |\n"),
    );
    push_fmt(
        &mut out,
        format_args!("| --- | ---: | ---: | ---: | ---: |\n"),
    );
    for (kind, counts) in kinds(&report.total) {
        push_fmt(
            &mut out,
            format_args!(
                "| {kind} | {} | {} | {} | {} |\n",
                counts.concrete,
                counts.generic,
                counts.erased,
                share(counts)
            ),
        );
    }
    out.push('\n');
    if let Some(rows) = sections {
        render_sections(&mut out, rows);
    }
    if let Some(baseline) = baseline {
        push_fmt(&mut out, format_args!("## Change vs baseline\n"));
        out.push('\n');
        push_fmt(
            &mut out,
            format_args!("| Kind | Baseline share | Current share | Erased delta |\n"),
        );
        push_fmt(&mut out, format_args!("| --- | ---: | ---: | ---: |\n"));
        for ((kind, now), (_, then)) in kinds(&report.total).into_iter().zip(kinds(&baseline.total))
        {
            let delta = i128::from(now.erased as u64) - i128::from(then.erased as u64);
            push_fmt(
                &mut out,
                format_args!(
                    "| {kind} | {} | {} | {delta:+} |\n",
                    share(then),
                    share(now)
                ),
            );
        }
        out.push('\n');
        if worsened.is_empty() {
            push_fmt(
                &mut out,
                format_args!("No program became less typed than its baseline record.\n"),
            );
        } else {
            push_fmt(
                &mut out,
                format_args!("**Less typed than the baseline:**\n"),
            );
            out.push('\n');
            for worsening in worsened {
                push_fmt(
                    &mut out,
                    format_args!("- `{}`: {}\n", worsening.program, worsening.detail),
                );
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails fast on what it set up")]
mod tests {
    use super::*;

    /// A report that does not say which files are tests.
    fn report_of(programs: Programs) -> TypednessReport {
        TypednessReport::from_programs(programs, None)
    }

    /// Counts with the given (concrete, generic, erased) for every kind.
    fn counts(concrete: usize, generic: usize, erased: usize) -> TypednessCounts {
        let kind = KindCounts::new(concrete, generic, erased);
        let mut counts = TypednessCounts::default();
        counts.values = kind;
        counts.reads = kind;
        counts.calls = kind;
        counts
    }

    /// Equal or fewer erased passes; any erased rise fails, per kind.
    #[test]
    fn erased_rise_is_less_typed() {
        assert_eq!(
            worsening(&counts(5, 1, 2), &counts(5, 1, 2)),
            Vec::<String>::new()
        );
        assert_eq!(
            worsening(&counts(7, 1, 1), &counts(5, 1, 2)),
            Vec::<String>::new()
        );
        // More values overall, same erased count.
        assert_eq!(
            worsening(&counts(10, 0, 2), &counts(5, 0, 2)),
            Vec::<String>::new()
        );
        // Erased rose, even though the share rose too.
        let rose = worsening(&counts(90, 0, 3), &counts(5, 0, 2));
        assert_eq!(rose.len(), 3);
        assert_eq!(rose[0], "values: erased 2 -> 3");
        // Only one kind's erased count rose: only that kind is reported.
        let mut one = counts(5, 0, 2);
        one.reads = KindCounts::new(5, 0, 3);
        assert_eq!(
            worsening(&one, &counts(5, 0, 2)),
            vec!["reads: erased 2 -> 3".to_owned()]
        );
    }

    /// A typed-share fall with erased counts not rising is not less typed:
    /// removing redundant concrete temporaries (let-temp elision) must pass.
    /// Under the old rule (share may not fall) this case failed.
    #[test]
    fn share_fall_without_erased_rise_passes() {
        // 5 typed of 7 -> 1 typed of 3: share 71% -> 33%, erased flat.
        assert_eq!(
            worsening(&counts(1, 0, 2), &counts(5, 0, 2)),
            Vec::<String>::new()
        );
        // Share fell and erased fell.
        assert_eq!(
            worsening(&counts(1, 0, 1), &counts(5, 0, 2)),
            Vec::<String>::new()
        );
        // The update takes such a record.
        let baseline = report_of(BTreeMap::from([(ProgramKey::new("p.ts"), counts(5, 0, 2))]));
        let report = report_of(BTreeMap::from([(ProgramKey::new("p.ts"), counts(1, 0, 2))]));
        assert_eq!(compare(&report, &baseline, &[]), Vec::new());
        assert_eq!(
            updated_baseline(&report, Some(&baseline), &[]).programs["p.ts"],
            counts(1, 0, 2)
        );
    }

    /// A baseline program that is no longer measured fails the gate, and keeps
    /// its record through `--update-baseline`, until it is retired by name.
    #[test]
    fn a_vanished_program_is_judged_and_never_erased_silently() {
        let baseline = report_of(BTreeMap::from([
            (ProgramKey::new("kept.ts"), counts(5, 0, 1)),
            (ProgramKey::new("gone.ts"), counts(5, 0, 1)),
        ]));
        let report = report_of(BTreeMap::from([(
            ProgramKey::new("kept.ts"),
            counts(5, 0, 1),
        )]));

        let worsened = compare(&report, &baseline, &[]);
        assert_eq!(worsened.len(), 1, "{worsened:?}");
        assert_eq!(worsened[0].program, "gone.ts");
        let updated = updated_baseline(&report, Some(&baseline), &[]);
        assert_eq!(updated.programs["gone.ts"], counts(5, 0, 1));
        assert_eq!(
            updated.total, baseline.total,
            "a kept record still counts in the total"
        );

        let retired = ["gone.ts".to_owned()];
        assert_eq!(compare(&report, &baseline, &retired), Vec::new());
        let updated = updated_baseline(&report, Some(&baseline), &retired);
        assert!(!updated.programs.contains_key("gone.ts"), "{updated:?}");
    }

    /// A generic value counts as typed, exactly like a concrete one.
    #[test]
    fn generic_counts_as_typed() {
        assert_eq!(
            share(KindCounts::new(4, 2, 1)),
            share(KindCounts::new(6, 0, 1))
        );
        assert_eq!(share(KindCounts::new(4, 2, 1)), "85.7%");
    }

    /// Programs are judged individually; new programs are not judged; a
    /// baseline program no longer measured is judged as vanished.
    #[test]
    fn compare_judges_each_program_and_the_total() {
        let baseline = report_of(BTreeMap::from([
            (ProgramKey::new("a.ts"), counts(5, 0, 1)),
            (ProgramKey::new("b.ts"), counts(5, 0, 1)),
        ]));
        let report = report_of(BTreeMap::from([
            (ProgramKey::new("a.ts"), counts(5, 0, 2)),
            (ProgramKey::new("new.ts"), counts(0, 0, 9)),
        ]));
        let worsened = compare(&report, &baseline, &[]);
        let programs = worsened
            .iter()
            .map(|w| w.program.as_str())
            .collect::<Vec<_>>();
        assert!(programs.contains(&"a.ts"));
        assert!(programs.contains(&"b.ts"));
        assert!(!programs.contains(&"new.ts"));
    }

    /// The update keeps the old record of a worsened or vanished program and
    /// takes the rest.
    #[test]
    fn update_never_snapshots_a_regression() {
        let baseline = report_of(BTreeMap::from([
            (ProgramKey::new("worse.ts"), counts(5, 0, 1)),
            (ProgramKey::new("better.ts"), counts(5, 0, 1)),
            (ProgramKey::new("gone.ts"), counts(1, 0, 0)),
        ]));
        let report = report_of(BTreeMap::from([
            (ProgramKey::new("worse.ts"), counts(5, 0, 3)),
            (ProgramKey::new("better.ts"), counts(6, 0, 0)),
            (ProgramKey::new("new.ts"), counts(2, 0, 0)),
        ]));
        let updated = updated_baseline(&report, Some(&baseline), &[]);
        assert_eq!(updated.programs["worse.ts"], counts(5, 0, 1));
        assert_eq!(updated.programs["better.ts"], counts(6, 0, 0));
        assert_eq!(updated.programs["new.ts"], counts(2, 0, 0));
        assert_eq!(updated.programs["gone.ts"], counts(1, 0, 0));
    }

    /// Every spelling of one path is one program.
    #[test]
    fn program_keys_do_not_depend_on_spelling() {
        for spelling in [
            "x/input.ts",
            "./x/input.ts",
            "x//input.ts",
            "x/./input.ts",
            "y/../x/input.ts",
            "x\\input.ts",
        ] {
            assert_eq!(
                ProgramKey::new(spelling).as_str(),
                "x/input.ts",
                "{spelling}"
            );
        }
        assert_eq!(ProgramKey::new("../a.ts").as_str(), "../a.ts");
        assert_eq!(ProgramKey::new("/abs/./a.ts").as_str(), "/abs/a.ts");
    }

    /// Two spellings of one program, given twice or written into one baseline,
    /// are an error instead of one record silently replacing the other.
    #[test]
    fn a_program_measured_twice_is_an_error() {
        let mut programs = Programs::new();
        merge_programs(
            &mut programs,
            BTreeMap::from([(ProgramKey::new("x.ts"), counts(0, 0, 0))]),
        )
        .expect("first");
        let error = merge_programs(
            &mut programs,
            BTreeMap::from([(ProgramKey::new("./x.ts"), counts(0, 0, 0))]),
        )
        .expect_err("a duplicate is refused");
        assert!(error.contains("x.ts"), "{error}");
        let text = r#"{"version":1,"total":{"values":{"concrete":0,"generic":0,"erased":0},"reads":{"concrete":0,"generic":0,"erased":0},"calls":{"concrete":0,"generic":0,"erased":0}},"programs":{"./x.ts":{"values":{"concrete":0,"generic":0,"erased":0},"reads":{"concrete":0,"generic":0,"erased":0},"calls":{"concrete":0,"generic":0,"erased":0}},"x.ts":{"values":{"concrete":0,"generic":0,"erased":0},"reads":{"concrete":0,"generic":0,"erased":0},"calls":{"concrete":0,"generic":0,"erased":0}}}}"#;
        let parsed = serde_json::from_str::<TypednessReport>(text)
            .expect_err("duplicate spellings")
            .to_string();
        assert!(parsed.contains("measured twice"), "{parsed}");
    }
}
