//! `smelt typedness-report --erasure-origins` — where each erased use of a
//! program lost its type first.
//!
//! The typedness report counts erased values, reads and calls; the erasure
//! report counts decisions. This view joins them
//! (`smelt_codegen_rust::ErasureView`): every erased use names one origin, the
//! first place its type was lost, so the causes of a program add up to its
//! erased uses and a chain of values or callers is counted once, at its start.
//!
//! It is a diagnostic: it judges nothing and has no baseline. The format is
//! documented in `docs/erasure-origins.md`.
//!
//! # Reconciliation
//!
//! The values, reads and calls of each file are compared with what
//! `smelt_codegen_rust::measure_typedness` counts for it; a difference is an
//! error, never a report.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use smelt_codegen_rust::{
    ErasedUse, ErasureView, KindCounts, LossStage, Lowered, TypednessCounts, TypednessMeasurement,
    UseKind,
};
use smelt_hir::{ErasureClass, Span};

use crate::{
    CliResult,
    call_attribution_report::{Files, line_column},
    file_sections::Groups,
    lowering::{self, LoweredCrate},
    package_sources::{ResolvedPackage, resolve_packages},
    report::{ReportFormat, Schema, SchemaVersion, bump, escape_cell, push_fmt},
    source_files::exclusion_base,
    typedness_report::{self, Input, ProgramKey},
};

/// Options for one run.
pub(crate) struct ErasureOriginsOptions<'a> {
    /// Manifests and source files.
    pub(crate) paths: &'a [PathBuf],
    /// Command-line defines, over a manifest's.
    pub(crate) defines: &'a [(String, String)],
    /// Output format.
    pub(crate) format: ReportFormat,
    /// `--group NAME=GLOB` divisions.
    pub(crate) groups: &'a [(String, String)],
}

/// The whole report.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ErasureOriginsReport {
    /// Format version.
    version: SchemaVersion<Self>,
    /// What was traced, per input.
    inputs: BTreeMap<String, InputSummary>,
    /// The first losses, most erased uses first.
    origins: Vec<OriginRecord>,
    /// The erased uses.
    uses: Vec<UseRecord>,
    /// The recorded decisions behind no erased use, by reason.
    unreached: BTreeMap<String, usize>,
}

impl Schema for ErasureOriginsReport {
    const NAME: &'static str = "erasure origins report";
    const VERSION: u32 = 1;
}

/// What was traced for one input.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct InputSummary {
    /// Every use by section and kind, erased or not.
    sections: BTreeMap<String, BTreeMap<UseKind, KindCounts>>,
}

/// One first loss.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct OriginRecord {
    /// The input it is in.
    input: String,
    /// Its place in the source; `None` for synthesized code.
    line: Option<u32>,
    /// The column.
    column: Option<u32>,
    /// The loss.
    #[serde(flatten)]
    origin: smelt_codegen_rust::Origin,
    /// The erased uses behind it, by section and kind.
    uses: BTreeMap<String, BTreeMap<UseKind, usize>>,
}

impl OriginRecord {
    /// The uses the typedness report counts.
    fn counted(&self) -> usize {
        self.uses
            .values()
            .flatten()
            .filter(|(kind, _)| kind.is_counted())
            .map(|(_, uses)| *uses)
            .sum()
    }

    /// Every use.
    fn total(&self) -> usize {
        self.uses.values().flat_map(BTreeMap::values).sum()
    }

    /// What makes origins one cause.
    fn cause(&self) -> Cause {
        Cause {
            stage: self.origin.stage,
            reason: self.origin.reason.clone(),
            class: self.origin.class,
            rule: self.origin.rule.clone(),
        }
    }
}

/// One erased use.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct UseRecord {
    /// The section it is counted in.
    section: String,
    /// Its line.
    line: Option<u32>,
    /// Its column.
    column: Option<u32>,
    /// The use; `origin` is a position in the report's `origins`.
    #[serde(flatten)]
    erased: ErasedUse,
}

/// One reason types are lost, over every place it does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Cause {
    /// The stage.
    stage: LossStage,
    /// The reason.
    reason: String,
    /// Whether a faithful lowering would be dynamic too.
    class: Option<ErasureClass>,
    /// What was decided.
    rule: String,
}

/// Trace the inputs and render the report.
pub(crate) fn erasure_origins_report(options: &ErasureOriginsOptions<'_>) -> CliResult<String> {
    let mut report = ErasureOriginsReport {
        version: SchemaVersion::CURRENT,
        inputs: BTreeMap::new(),
        origins: Vec::new(),
        uses: Vec::new(),
        unreached: BTreeMap::new(),
    };
    for path in options.paths {
        let name = path.to_string_lossy().replace('\\', "/");
        let traced = match typedness_report::input_of(path)? {
            Input::Sidecar(_) => {
                return Err(format!(
                    "`{name}` records totals only: give the manifest or a source file to trace \
                     its erased uses"
                )
                .into());
            }
            Input::Manifest => trace_manifest(path, options.defines)
                .map_err(|error| format!("cannot trace manifest `{name}`: {error}"))?,
            Input::Source => {
                trace_source(&name).map_err(|error| format!("cannot trace `{name}`: {error}"))?
            }
        };
        let key = ProgramKey::new(&name).to_string();
        if report.inputs.contains_key(&key) {
            return Err(format!("`{key}` is given twice; each input may be given once").into());
        }
        report.add(&key, &traced, options.groups)?;
    }
    report.rank();
    Ok(match options.format {
        ReportFormat::Json => {
            let mut text = serde_json::to_string_pretty(&report)?;
            text.push('\n');
            text
        }
        ReportFormat::Markdown => render_markdown(&report),
    })
}

/// A traced program with what names its places.
struct Traced {
    /// Its erased uses.
    view: ErasureView,
    /// The crate it was lowered to.
    lowered: LoweredCrate,
    /// The names of its files.
    files: Files,
}

impl Traced {
    /// The line and column of a place.
    fn position(&self, span: Option<Span>) -> (Option<u32>, Option<u32>) {
        span.and_then(|place| line_column(&self.lowered.sources, place.file, place.start))
            .unzip()
    }

    /// The section of the file `file`: whose code it is, and its group.
    fn section(&self, file: &str, groups: Option<&Groups<'_>>) -> String {
        let mut section = self.files.origin(file).label().to_owned();
        if let Some(named) = groups {
            push_fmt(
                &mut section,
                format_args!(": {}", named.name_of(&self.files.shown(file))),
            );
        }
        section
    }
}

/// Trace one source file and its local imports.
fn trace_source(name: &str) -> CliResult<Traced> {
    let lowered = typedness_report::lower_source(name)?;
    trace(lowered, &exclusion_base(Path::new(".")), &[])
}

/// Trace every source of a manifest.
fn trace_manifest(path: &Path, defines: &[(String, String)]) -> CliResult<Traced> {
    let (config, lowered) = typedness_report::lower_manifest(path, defines)?;
    let manifest_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let packages = resolve_packages(&config, manifest_dir)?;
    trace(lowered, &exclusion_base(manifest_dir), &packages)
}

/// Trace `lowered`, naming files relative to `base` and the files of
/// `packages` relative to their package.
fn trace(lowered: LoweredCrate, base: &Path, packages: &[ResolvedPackage]) -> CliResult<Traced> {
    let emittable = lowering::lower_to_emittable_mir(&lowered.krate)?;
    let mut erasures = lowered.krate.erasures.clone();
    erasures.extend(emittable.settled);
    let settled = smelt_codegen_rust::SettledProgram::of(&emittable.mir)?;
    let program = settled.prepare()?;
    let view = program.trace_erasure(&Lowered {
        krate: &lowered.krate,
        erasures: &erasures,
        texts: lowered.sources.texts(),
    })?;
    reconcile(&view, &program.measure_typedness()?)?;
    let files = Files::of(&lowered, base, packages);
    Ok(Traced {
        view,
        lowered,
        files,
    })
}

/// Check that the counted uses of every file are what the typedness metric
/// counts there.
///
/// # Errors
///
/// When a file's counts differ, naming it: the origins would explain another
/// number than the one they are read next to.
fn reconcile(view: &ErasureView, measured: &TypednessMeasurement) -> Result<(), String> {
    let files: BTreeSet<&String> = measured.files.keys().chain(view.totals.keys()).collect();
    for file in files {
        let traced = view.counted(file);
        let counted = measured
            .files
            .get(file)
            .copied()
            .unwrap_or_else(TypednessCounts::default);
        if traced != counted {
            return Err(format!(
                "the traced uses of `{file}` do not add up to its typedness counts: {traced:?} \
                 traced, {counted:?} counted"
            ));
        }
    }
    Ok(())
}

impl ErasureOriginsReport {
    /// Add the traced program `input`.
    fn add(
        &mut self,
        input: &str,
        traced: &Traced,
        flags: &[(String, String)],
    ) -> Result<(), String> {
        let shown: BTreeSet<String> = traced
            .view
            .totals
            .keys()
            .map(|file| traced.files.shown(file))
            .collect();
        let named = Groups::new(flags, shown.iter().map(String::as_str))?;
        let groups = (!flags.is_empty()).then_some(&named);
        let mut summary = InputSummary::default();
        for (file, kinds) in &traced.view.totals {
            let section = summary
                .sections
                .entry(traced.section(file, groups))
                .or_default();
            for (kind, counts) in kinds {
                section.entry(*kind).or_default().merge(*counts);
            }
        }
        self.inputs.insert(input.to_owned(), summary);
        for record in &traced.view.unreached {
            bump(&mut self.unreached, record.reason.name().to_owned(), 1);
        }
        let first = self.origins.len();
        self.origins
            .extend(traced.view.origins.iter().map(|origin| {
                let (line, column) = traced.position(origin.span);
                let mut shown_origin = origin.clone();
                shown_origin.file = traced.files.shown(&origin.file);
                OriginRecord {
                    input: input.to_owned(),
                    line,
                    column,
                    origin: shown_origin,
                    uses: BTreeMap::new(),
                }
            }));
        for erased in &traced.view.uses {
            let section = traced.section(&erased.file, groups);
            let (line, column) = traced.position(erased.span);
            let mut shown_use = erased.clone();
            shown_use.file = traced.files.shown(&erased.file);
            shown_use.origin = first.saturating_add(erased.origin);
            if let Some(origin) = self.origins.get_mut(shown_use.origin) {
                bump(
                    origin.uses.entry(section.clone()).or_default(),
                    erased.kind,
                    1,
                );
            }
            self.uses.push(UseRecord {
                section,
                line,
                column,
                erased: shown_use,
            });
        }
        Ok(())
    }

    /// Put the origins with the most counted uses first, without those no use
    /// leads to, and renumber the uses.
    fn rank(&mut self) {
        let mut order: Vec<(usize, OriginRecord)> = std::mem::take(&mut self.origins)
            .into_iter()
            .enumerate()
            .filter(|(_, origin)| origin.total() > 0)
            .collect();
        order.sort_by_key(|(_, origin)| std::cmp::Reverse((origin.counted(), origin.total())));
        let places: BTreeMap<usize, usize> = order
            .iter()
            .enumerate()
            .map(|(place, (position, _))| (*position, place))
            .collect();
        for record in &mut self.uses {
            if let Some(place) = places.get(&record.erased.origin) {
                record.erased.origin = *place;
            }
        }
        self.origins = order.into_iter().map(|(_, origin)| origin).collect();
    }
}

/// How many origins, and which uses, one cause has.
#[derive(Clone, Copy, Debug, Default)]
struct Weight {
    /// Places that lose a type for it.
    origins: usize,
    /// Erased values, reads and calls behind them.
    counted: usize,
    /// Every erased use.
    total: usize,
}

/// Origins and causes listed in Markdown.
const LISTED: usize = 40;

/// Render the Markdown report.
fn render_markdown(report: &ErasureOriginsReport) -> String {
    let mut out = String::from("# Erasure origins\n\n");
    for (input, summary) in &report.inputs {
        push_fmt(&mut out, format_args!("## `{input}`\n\n"));
        out.push_str("| Files | Use | Concrete | Generic | Erased |\n");
        out.push_str("| --- | --- | ---: | ---: | ---: |\n");
        for (section, kinds) in &summary.sections {
            for (kind, counts) in kinds {
                push_fmt(
                    &mut out,
                    format_args!(
                        "| {section} | {} | {} | {} | {} |\n",
                        kebab(kind),
                        counts.concrete,
                        counts.generic,
                        counts.erased
                    ),
                );
            }
        }
        out.push('\n');
    }
    render_causes(&mut out, report);
    render_origins(&mut out, report);
    out
}

/// The causes, by the counted uses behind them.
fn render_causes(out: &mut String, report: &ErasureOriginsReport) {
    let mut causes: BTreeMap<Cause, Weight> = BTreeMap::new();
    for origin in &report.origins {
        let weight = causes.entry(origin.cause()).or_default();
        weight.origins = weight.origins.saturating_add(1);
        weight.counted = weight.counted.saturating_add(origin.counted());
        weight.total = weight.total.saturating_add(origin.total());
    }
    let mut ranked: Vec<_> = causes.into_iter().collect();
    ranked.sort_by_key(|(_, weight)| std::cmp::Reverse((weight.counted, weight.total)));
    out.push_str(
        "## Causes\n\n| Stage | Reason | Class | Rule | Places | Values, reads, calls | All uses \
         |\n| --- | --- | --- | --- | ---: | ---: | ---: |\n",
    );
    for (cause, weight) in ranked {
        push_fmt(
            out,
            format_args!(
                "| {} | {} | {} | {} | {} | {} | {} |\n",
                kebab(cause.stage),
                cause.reason,
                cause.class.map_or_else(|| "unknown".to_owned(), kebab),
                escape_cell(&cause.rule),
                weight.origins,
                weight.counted,
                weight.total
            ),
        );
    }
    out.push('\n');
}

/// The places with the most uses behind them.
fn render_origins(out: &mut String, report: &ErasureOriginsReport) {
    out.push_str(
        "## First losses\n\n| Place | Owner | Subject | Reason | Rule | Values, reads, calls | \
         All uses |\n| --- | --- | --- | --- | --- | ---: | ---: |\n",
    );
    for origin in report.origins.iter().take(LISTED) {
        let line = origin
            .line
            .map_or_else(String::new, |line| format!(":{line}"));
        push_fmt(
            out,
            format_args!(
                "| `{}{line}` | {} | {} | {} | {} | {} | {} |\n",
                origin.origin.file,
                escape_cell(&origin.origin.owner),
                escape_cell(&origin.origin.subject),
                origin.origin.reason,
                escape_cell(&origin.origin.rule),
                origin.counted(),
                origin.total()
            ),
        );
    }
    out.push('\n');
}

/// A serialized unit variant's name, as the JSON report spells it.
fn kebab(value: impl Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|name| name.as_str().map(str::to_owned))
        .unwrap_or_default()
}
