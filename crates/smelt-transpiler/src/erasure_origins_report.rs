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
//! Beside the uses, per input:
//!
//! - [`intake`]: what became of its sources before MIR. An input that does not
//!   lower is reported with the stage it stopped at and what was rejected, and
//!   the other inputs are still measured;
//! - [`emitted`]: what the Rust written from the same plan says, read from its
//!   text.
//!
//! [`compare`] sets two runs side by side.
//!
//! # Reconciliation
//!
//! The values, reads and calls of each file are compared with what
//! `smelt_codegen_rust::measure_typedness` counts for it; a difference is an
//! error, never a report.

mod compare;
mod emitted;
mod intake;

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
    config_parser,
    file_sections::Groups,
    lowering,
    package_sources::{ResolvedPackage, resolve_packages},
    report::{self, ReportFormat, Schema, SchemaVersion, bump, escape_cell, push_fmt},
    typedness_report::{self, Input, ProgramKey},
};

use emitted::Emitted;
use intake::{Intake, Source, Stage, TakenIn};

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
    /// An earlier run to compare with.
    pub(crate) against: Option<&'a Path>,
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
    /// What became of its sources.
    intake: Intake,
    /// What the emitted Rust says; absent when none was emitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emitted: Option<Emitted>,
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
    /// What the source says there, shortened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    /// The type the TypeScript checker gives the place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checker: Option<String>,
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
    /// The type the TypeScript checker gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checker: Option<String>,
    /// The use; `origin` is a position in the report's `origins`.
    #[serde(flatten)]
    erased: ErasedUse,
}

/// One reason types are lost, over every place it does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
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

/// Trace the inputs and render the report, or its difference from an earlier
/// one.
pub(crate) fn erasure_origins_report(options: &ErasureOriginsOptions<'_>) -> CliResult<String> {
    let mut report = ErasureOriginsReport {
        version: SchemaVersion::CURRENT,
        inputs: BTreeMap::new(),
        origins: Vec::new(),
        uses: Vec::new(),
        unreached: BTreeMap::new(),
    };
    for path in options.paths {
        report.take(path, options)?;
    }
    report.rank();
    if let Some(earlier) = options.against {
        return compare::compare(&report, earlier, options.format);
    }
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
    /// What its emitted Rust says.
    emitted: Option<Emitted>,
    /// The crate it was lowered to, and the checker's types.
    taken: TakenIn,
    /// The names of its files.
    files: Files,
}

impl Traced {
    /// The line and column of a place.
    fn position(&self, span: Option<Span>) -> (Option<u32>, Option<u32>) {
        span.and_then(|place| line_column(&self.taken.lowered.sources, place.file, place.start))
            .unzip()
    }

    /// The type the checker gives a place.
    fn checked(&self, span: Option<Span>) -> Option<String> {
        self.taken.types.at(span?).map(|shape| shortened(&shape))
    }

    /// What the source says at a place.
    fn text(&self, span: Option<Span>) -> Option<String> {
        let place = span?;
        let range = usize::try_from(place.start).ok()?..usize::try_from(place.end).ok()?;
        let text = self.taken.lowered.sources.text(place.file)?.get(range)?;
        (!text.trim().is_empty()).then(|| shortened(text))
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

/// `text` on one line, its end cut when it is long.
fn shortened(text: &str) -> String {
    /// Characters kept.
    const KEPT: usize = 120;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut kept: String = line.chars().take(KEPT).collect();
    if line.chars().nth(KEPT).is_some() {
        kept.push('…');
    }
    kept
}

/// Lower `source` and trace it, naming the files of `packages` relative to
/// their package. `None` with where it stopped when it does not get to MIR.
///
/// # Errors
///
/// When its files cannot be listed, or the trace does not add up.
fn trace(source: &Source<'_>, packages: &[ResolvedPackage]) -> CliResult<(Intake, Option<Traced>)> {
    let (mut intake, taken) = Intake::of(source, packages)?;
    let Some(program) = taken else {
        return Ok((intake, None));
    };
    let krate = &program.lowered.krate;
    let lowered = intake::guarded(|| lowering::lower_to_emittable_mir(krate, None));
    let Some(emittable) = intake.reached(Stage::Mir, lowered) else {
        return Ok((intake, None));
    };
    let mut erasures = krate.erasures.clone();
    erasures.extend(emittable.settled);
    let measured = intake::guarded(|| {
        let settled = smelt_codegen_rust::SettledProgram::of_planned(&emittable.mir)?;
        let prepared = settled.prepare()?;
        let view = prepared.trace_erasure(&Lowered {
            krate,
            erasures: &erasures,
            texts: program.lowered.sources.texts(),
        })?;
        Ok((view, prepared.measure_typedness()?))
    });
    let Some((view, counted)) = intake.reached(Stage::Emit, measured) else {
        return Ok((intake, None));
    };
    reconcile(&view, &counted)?;
    let written = intake::guarded(|| {
        Ok(smelt_codegen_rust::emit_program_source(
            emittable.mir.mir(),
            krate,
        )?)
    });
    let emitted = intake
        .reached(Stage::Emit, written)
        .map(|text| Emitted::of(&text, &view.signatures));
    let files = Files::of(&program.lowered, &source.base(), packages);
    let traced = Traced {
        view,
        emitted,
        taken: program,
        files,
    };
    Ok((intake, Some(traced)))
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
    /// Take in the input at `path`: trace a program, or read a report of this
    /// kind that an earlier run wrote.
    ///
    /// # Errors
    ///
    /// When it cannot be read, is given twice, or holds totals only.
    fn take(&mut self, path: &Path, options: &ErasureOriginsOptions<'_>) -> CliResult<()> {
        let name = path.to_string_lossy().replace('\\', "/");
        let failed = |error: Box<dyn std::error::Error>| format!("cannot trace `{name}`: {error}");
        let (intake, traced) = match typedness_report::input_of(path)? {
            Input::Sidecar(file) => return self.absorb(&name, &file),
            Input::Manifest => {
                let mut config = config_parser::parse_path(path)?;
                config.extend_defines(options.defines.iter().cloned());
                let dir = path.parent().unwrap_or_else(|| Path::new("."));
                let packages = resolve_packages(&config, dir).map_err(failed)?;
                trace(&Source::Manifest(&config, path), &packages).map_err(failed)?
            }
            Input::Source => {
                std::fs::metadata(path).map_err(|error| failed(error.into()))?;
                trace(&Source::File(&name), &[]).map_err(failed)?
            }
        };
        let key = ProgramKey::new(&name).to_string();
        self.claim(
            &key,
            InputSummary {
                intake,
                ..InputSummary::default()
            },
        )?;
        if let Some(program) = traced {
            self.add(&key, &program, options.groups)?;
        }
        Ok(())
    }

    /// Enter the input `key`.
    fn claim(&mut self, key: &str, summary: InputSummary) -> Result<(), String> {
        if self.inputs.insert(key.to_owned(), summary).is_some() {
            return Err(format!(
                "`{key}` is given twice; each input may be given once"
            ));
        }
        Ok(())
    }

    /// Take in the report `file` holds, given as `name`.
    fn absorb(&mut self, name: &str, file: &Path) -> CliResult<()> {
        let earlier: Self = report::load_json(file, "").map_err(|_error| {
            format!(
                "`{name}` is no report of this kind; a typedness sidecar records totals only: \
                 give the manifest or a source file to trace its erased uses"
            )
        })?;
        for (key, summary) in earlier.inputs {
            self.claim(&key, summary)?;
        }
        let first = self.origins.len();
        self.origins.extend(earlier.origins);
        self.uses.extend(earlier.uses.into_iter().map(|mut record| {
            record.erased.origin = record.erased.origin.saturating_add(first);
            record.erased.also = record.erased.also.map(|also| also.saturating_add(first));
            record
        }));
        for (reason, records) in earlier.unreached {
            bump(&mut self.unreached, reason, records);
        }
        Ok(())
    }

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
        let summary = self.inputs.entry(input.to_owned()).or_default();
        summary.emitted.clone_from(&traced.emitted);
        for (file, kinds) in &traced.view.totals {
            let section = summary
                .sections
                .entry(traced.section(file, groups))
                .or_default();
            for (kind, counts) in kinds {
                section.entry(*kind).or_default().merge(*counts);
            }
        }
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
                    source: traced.text(origin.span),
                    checker: traced.checked(origin.span),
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
            shown_use.also = erased.also.map(|also| first.saturating_add(also));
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
                checker: traced.checked(erased.span),
                erased: shown_use,
            });
        }
        Ok(())
    }

    /// Put the origins with the most counted uses first, without those no use
    /// leads to, and renumber the uses.
    fn rank(&mut self) {
        let second: BTreeSet<usize> = self
            .uses
            .iter()
            .filter_map(|record| record.erased.also)
            .collect();
        let mut order: Vec<(usize, OriginRecord)> = std::mem::take(&mut self.origins)
            .into_iter()
            .enumerate()
            .filter(|(position, origin)| origin.total() > 0 || second.contains(position))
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
            record.erased.also = record
                .erased
                .also
                .and_then(|also| places.get(&also).copied());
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
