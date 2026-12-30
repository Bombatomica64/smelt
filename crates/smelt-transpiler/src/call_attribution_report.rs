//! `smelt typedness-report --call-attribution` — what each call lands in and
//! what it enters.
//!
//! The typedness report counts a call by its result. A call that erases its
//! arguments, runs an erased body and converts the answer back to `f64` is a
//! concrete call there. This view shows, next to that class, the
//! implementation the call enters and the first reason it is not fully typed
//! (`smelt_codegen_rust::attribute_calls`).
//!
//! It is a diagnostic: it judges nothing, has no baseline, and the default
//! report never changes because of it.
//!
//! # Inputs
//!
//! Manifests and source files, lowered in-process as the report lowers them. A
//! `smelt-typedness.json` sidecar holds totals only, so its calls are listed as
//! an aggregate ([`Aggregate`]) and never broken down.
//!
//! # Whose code
//!
//! A program that takes in package sources (`[packages.<name>]`, or a file
//! under `node_modules`) ships its own code and the packages': its files are
//! `application`, the packages' are `library` and named by their package
//! (`remeda/src/pipe.ts`). A manifest without packages is
//! the library itself, as in the typedness report. Test files are the ones
//! `test-globs` select, and `--group NAME=GLOB` divides each kind further.
//!
//! # Reconciliation
//!
//! The calls attributed to each file are tallied and compared with what
//! `smelt_codegen_rust::measure_typedness` counts for it; a difference is an
//! error, never a report.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use serde::Serialize;
use smelt_codegen_rust::{
    CallAttribution, CallKind, CallTarget, CauseStage, CrateKind, DestinationArgument, KindCounts,
    StatedArgument, TypeArgument, Typedness, TypednessMeasurement,
};
use smelt_frontend_ts::camel_to_snake;
use smelt_hir::FileId;

use crate::{
    CliResult,
    file_sections::{FileKind, Groups, display_relative},
    lowering::{self, LoweredCrate, LoweredSources},
    package_sources::{ResolvedPackage, resolve_packages},
    pipeline::codegen_crate_kind,
    report::{ReportFormat, Schema, SchemaVersion, bump, escape_cell, push_fmt},
    source_files::{exclusion_base, manifest_relative_path},
    typedness_report::{self, Input, ProgramKey},
};

/// Options for one attribution run.
pub(crate) struct CallAttributionOptions<'a> {
    /// Inputs; see the module docs.
    pub(crate) paths: &'a [PathBuf],
    /// Command-line defines, over a manifest's.
    pub(crate) defines: &'a [(String, String)],
    /// Output format.
    pub(crate) format: ReportFormat,
    /// Functions whose calls are listed one by one; in JSON, the only calls
    /// written.
    pub(crate) functions: &'a [String],
    /// `--group NAME=GLOB` divisions.
    pub(crate) groups: &'a [(String, String)],
}

/// Whose code a file is; see the module docs.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Origin {
    /// The program's own code, when it also takes in packages.
    Application,
    /// A package's code, or the measured library's.
    Library,
    /// A file the manifest's `test-globs` selected.
    Test,
}

impl Origin {
    /// The origin's name in a report.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::Library => "library",
            Self::Test => "test",
        }
    }
}

/// One call in the report.
#[derive(Clone, Debug, Serialize)]
struct CallRecord {
    /// The section the call is counted in.
    section: String,
    /// The call's line; `None` for synthesized code.
    line: Option<u32>,
    /// The call's column.
    column: Option<u32>,
    /// The call.
    #[serde(flatten)]
    call: CallAttribution,
}

/// An input that holds totals only.
#[derive(Clone, Debug, Serialize)]
struct Aggregate {
    /// The input.
    input: String,
    /// The programs it records.
    programs: usize,
    /// Their call counts.
    calls: KindCounts,
}

/// The whole report.
#[derive(Debug, Serialize)]
struct CallAttributionReport {
    /// Format version.
    version: SchemaVersion<Self>,
    /// The calls the typedness report counts, per attributed input.
    inputs: BTreeMap<String, InputSummary>,
    /// Inputs that hold totals only.
    aggregate_only: Vec<Aggregate>,
    /// The calls.
    calls: Vec<CallRecord>,
}

impl Schema for CallAttributionReport {
    const NAME: &'static str = "call attribution report";
    const VERSION: u32 = 1;
}

/// What was attributed for one input.
#[derive(Clone, Debug, Serialize)]
struct InputSummary {
    /// The calls the typedness report counts.
    counted: KindCounts,
    /// The calls it does not count.
    not_counted: usize,
}

/// How typed what a call enters is.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Entered {
    /// A signature with no erased part at this call.
    Concrete,
    /// A signature at the caller's own type parameters.
    Generic,
    /// A typed definition, entered with an erased type argument.
    ErasedInstance,
    /// A definition whose signature is erased.
    Erased,
    /// Smelt's runtime.
    Runtime,
    /// No implementation is known.
    Unknown,
}

impl Entered {
    /// Every class, in column order.
    const ALL: [Self; 6] = [
        Self::Concrete,
        Self::Generic,
        Self::ErasedInstance,
        Self::Erased,
        Self::Runtime,
        Self::Unknown,
    ];

    /// The class of `target`.
    fn of(target: &CallTarget) -> Self {
        if let CallTarget::Known(implementation) = target {
            if implementation.definition == Typedness::Erased {
                Self::Erased
            } else if implementation.instance == Typedness::Erased {
                Self::ErasedInstance
            } else if implementation.instance == Typedness::Generic {
                Self::Generic
            } else {
                Self::Concrete
            }
        } else if matches!(target, CallTarget::Runtime { .. }) {
            Self::Runtime
        } else {
            Self::Unknown
        }
    }

    /// The class's column title.
    const fn label(self) -> &'static str {
        match self {
            Self::Concrete => "Concrete",
            Self::Generic => "Generic",
            Self::ErasedInstance => "Erased instance",
            Self::Erased => "Erased",
            Self::Runtime => "Runtime",
            Self::Unknown => "Not known",
        }
    }
}

/// Run the attribution and render it.
pub(crate) fn call_attribution_report(options: &CallAttributionOptions<'_>) -> CliResult<String> {
    let mut inputs = BTreeMap::new();
    let mut aggregate_only = Vec::new();
    let mut calls = Vec::new();
    for path in options.paths {
        let name = path.to_string_lossy().replace('\\', "/");
        let attributed = match typedness_report::input_of(path)? {
            Input::Sidecar(sidecar) => {
                let recorded = typedness_report::load_sidecar(&sidecar)?;
                aggregate_only.push(Aggregate {
                    input: name,
                    programs: recorded.programs.len(),
                    calls: recorded.total.calls,
                });
                continue;
            }
            Input::Manifest => attribute_manifest(path, options.defines)
                .map_err(|error| format!("cannot attribute manifest `{name}`: {error}"))?,
            Input::Source => attribute_source(&name)
                .map_err(|error| format!("cannot attribute `{name}`: {error}"))?,
        };
        let key = ProgramKey::new(&name).to_string();
        if inputs.insert(key.clone(), attributed.summary).is_some() {
            return Err(format!("`{key}` is given twice; each input may be given once").into());
        }
        calls.extend(attributed.calls);
    }
    let groups = Groups::new(
        options.groups,
        calls.iter().map(|(_, call)| call.call.file.as_str()),
    )?;
    let named = calls
        .into_iter()
        .map(|(origin, mut record)| {
            origin.label().clone_into(&mut record.section);
            if !options.groups.is_empty() {
                let group = groups.name_of(&record.call.file);
                push_fmt(&mut record.section, format_args!(": {group}"));
            }
            record
        })
        .collect();
    let mut report = CallAttributionReport {
        version: SchemaVersion::CURRENT,
        inputs,
        aggregate_only,
        calls: named,
    };
    Ok(match options.format {
        ReportFormat::Json => {
            if !options.functions.is_empty() {
                report
                    .calls
                    .retain(|record| concerns(&record.call, options.functions));
            }
            let mut text = serde_json::to_string_pretty(&report)?;
            text.push('\n');
            text
        }
        ReportFormat::Markdown => render_markdown(&report, options.functions),
    })
}

/// The attribution of one input.
struct Attributed {
    /// Its totals.
    summary: InputSummary,
    /// Its calls, with whose code makes them.
    calls: Vec<(Origin, CallRecord)>,
}

/// Attribute the calls of one source file and its local imports.
fn attribute_source(name: &str) -> CliResult<Attributed> {
    let lowered = typedness_report::lower_source(name)?;
    let base = exclusion_base(Path::new("."));
    // One file is a program of its own, as `smelt build` makes of it.
    attribute(&lowered, &base, &[], CrateKind::Program)
}

/// Attribute the calls of every source of a manifest.
fn attribute_manifest(path: &Path, defines: &[(String, String)]) -> CliResult<Attributed> {
    let (config, lowered) = typedness_report::lower_manifest(path, defines)?;
    let manifest_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let packages = resolve_packages(&config, manifest_dir)?;
    let kind = codegen_crate_kind(config.output_kind());
    attribute(&lowered, &exclusion_base(manifest_dir), &packages, kind)
}

/// Attribute the calls of `lowered`, naming files relative to `base` and the
/// files of `packages` relative to their package. The signatures are those of a
/// crate of `kind`.
fn attribute(
    lowered: &LoweredCrate,
    base: &Path,
    packages: &[ResolvedPackage],
    kind: CrateKind,
) -> CliResult<Attributed> {
    let emittable = lowering::lower_to_emittable_mir(&lowered.krate, None)?;
    let mut erasures = lowered.krate.erasures.clone();
    erasures.extend(emittable.settled);
    let settled = smelt_codegen_rust::SettledProgram::of_planned(&emittable.mir)?;
    let program = settled.prepare_for(kind)?;
    let attributions = program.attribute_calls(&erasures)?;
    let measured = program.measure_typedness()?;
    let counted = reconcile(&attributions.calls, &measured)?;

    let files = Files::of(lowered, base, packages);
    let not_counted = attributions
        .calls
        .iter()
        .filter(|call| call.counted.is_none())
        .count();
    let calls = attributions
        .calls
        .into_iter()
        .map(|mut call| {
            let origin = files.origin(&call.file);
            call.file = files.shown(&call.file);
            if let CallTarget::Known(implementation) = &mut call.target {
                implementation.file = implementation.file.as_ref().map(|file| files.shown(file));
            }
            let position = line_column(&lowered.sources, call.span.file, call.span.start);
            let record = CallRecord {
                section: String::new(),
                line: position.map(|(line, _)| line),
                column: position.map(|(_, column)| column),
                call,
            };
            (origin, record)
        })
        .collect();
    Ok(Attributed {
        summary: InputSummary {
            counted,
            not_counted,
        },
        calls,
    })
}

/// The line and column of an offset of a lowered source.
pub(crate) fn line_column(
    sources: &LoweredSources,
    file: FileId,
    offset: u32,
) -> Option<(u32, u32)> {
    smelt_hir::line_col(sources.text(file)?, offset)
}

/// Check that the counted calls of every file are the calls the typedness
/// metric counts there, and return their sum.
///
/// # Errors
///
/// When a file's calls differ, naming it: the breakdown would explain another
/// number than the one it is read next to.
fn reconcile(
    calls: &[CallAttribution],
    measured: &TypednessMeasurement,
) -> Result<KindCounts, String> {
    let mut tallied: BTreeMap<&str, KindCounts> = BTreeMap::new();
    for call in calls {
        if let Some(class) = call.counted {
            tallied.entry(&call.file).or_default().add(class);
        }
    }
    let files: BTreeSet<&str> = measured
        .files
        .keys()
        .map(String::as_str)
        .chain(tallied.keys().copied())
        .collect();
    for file in files {
        let attributed = tallied.get(file).copied().unwrap_or_default();
        let counted = measured
            .files
            .get(file)
            .map_or_default(|counts| counts.calls);
        if attributed != counted {
            return Err(format!(
                "the attributed calls of `{file}` do not add up to its typedness counts: \
                 {attributed:?} attributed, {counted:?} counted"
            ));
        }
    }
    Ok(measured.total().calls)
}

/// The names and origins of a crate's files, by the path MIR records.
pub(crate) struct Files(BTreeMap<String, (String, Origin)>);

/// The name of a file of one of `packages`: its package's and its path inside
/// it. A package may live outside the manifest's directory, where a relative
/// path would name this machine's folders.
pub(crate) fn package_path(path: &Path, packages: &[ResolvedPackage]) -> Option<String> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    packages.iter().find_map(|package| {
        let inside = canonical.strip_prefix(&package.root).ok()?;
        Some(format!("{}/{}", package.name, display_relative(inside)))
    })
}

impl Files {
    /// Every file `lowered` was lowered from.
    pub(crate) fn of(lowered: &LoweredCrate, base: &Path, packages: &[ResolvedPackage]) -> Self {
        let name_inside = |path: &Path| package_path(path, packages);
        let modules = lowered
            .krate
            .modules
            .iter()
            .map(|module| {
                let path = Path::new(&module.source.path);
                let shown_inside = name_inside(path);
                let installed = path
                    .components()
                    .any(|component| component.as_os_str() == "node_modules");
                let foreign = shown_inside.is_some() || installed;
                let shown = shown_inside
                    .unwrap_or_else(|| display_relative(&manifest_relative_path(path, base)));
                let kind = lowered.sources.kind(module.source.file);
                (&module.source.path, shown, kind, foreign)
            })
            .collect::<Vec<_>>();
        let takes_packages = modules.iter().any(|(.., foreign)| *foreign);
        Self(
            modules
                .into_iter()
                .map(|(path, shown, kind, foreign)| {
                    let origin = match kind {
                        FileKind::Test => Origin::Test,
                        FileKind::Library if takes_packages && !foreign => Origin::Application,
                        FileKind::Library => Origin::Library,
                    };
                    (path.clone(), (shown, origin))
                })
                .collect(),
        )
    }

    /// The name `file` is shown under.
    pub(crate) fn shown(&self, file: &str) -> String {
        self.0
            .get(file)
            .map_or_else(|| file.to_owned(), |(shown, _)| shown.clone())
    }

    /// Whose code `file` is.
    pub(crate) fn origin(&self, file: &str) -> Origin {
        self.0
            .get(file)
            .map_or(Origin::Library, |(_, origin)| *origin)
    }
}

/// Whether `call` is made by, or enters, one of `functions`. MIR holds a
/// TypeScript name in Rust's spelling, so either spelling selects it. A closure
/// (`name#3 in outer`) belongs to the function it is written in.
fn concerns(call: &CallAttribution, functions: &[String]) -> bool {
    let target = if let CallTarget::Known(implementation) = &call.target {
        Some(implementation.name.as_str())
    } else {
        None
    };
    let named = [Some(call.owner.as_str()), target]
        .into_iter()
        .flatten()
        .map(|name| camel_to_snake(name.rsplit_once(" in ").map_or(name, |(_, outer)| outer)))
        .collect::<Vec<_>>();
    functions
        .iter()
        .any(|function| named.contains(&camel_to_snake(function)))
}

/// Calls by the class of what they enter.
type ByEntered = BTreeMap<Entered, usize>;

/// Append a table counting calls by row and by what they enter.
fn render_matrix<K: Ord>(
    out: &mut String,
    titles: &str,
    columns: usize,
    rows: &BTreeMap<K, ByEntered>,
    label: impl Fn(&K) -> String,
) {
    push_fmt(out, format_args!("| {titles} | Calls |"));
    for class in Entered::ALL {
        push_fmt(out, format_args!(" {} |", class.label()));
    }
    out.push_str("\n|");
    for _ in 0..columns {
        out.push_str(" --- |");
    }
    out.push_str(" ---: |");
    for _ in Entered::ALL {
        out.push_str(" ---: |");
    }
    out.push('\n');
    for (row, cells) in rows {
        push_fmt(
            out,
            format_args!("| {} | {} |", label(row), cells.values().sum::<usize>()),
        );
        for class in Entered::ALL {
            push_fmt(
                out,
                format_args!(" {} |", cells.get(&class).copied().unwrap_or(0)),
            );
        }
        out.push('\n');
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

/// Erased implementations and unknown targets listed before the rest is summed.
const LISTED: usize = 20;

/// Render the Markdown report.
fn render_markdown(report: &CallAttributionReport, functions: &[String]) -> String {
    let mut out = String::from("# Call attribution\n\n");
    for (input, summary) in &report.inputs {
        push_fmt(
            &mut out,
            format_args!(
                "- `{input}`: {} calls counted by the typedness report ({} concrete, {} generic, \
                 {} erased), {} more it does not count\n",
                summary.counted.total(),
                summary.counted.concrete,
                summary.counted.generic,
                summary.counted.erased,
                summary.not_counted
            ),
        );
    }
    for aggregate in &report.aggregate_only {
        push_fmt(
            &mut out,
            format_args!(
                "- `{}`: totals only, {} calls of {} program(s) ({} concrete, {} generic, {} \
                 erased). A sidecar does not record single calls; give the manifest to explain \
                 them\n",
                aggregate.input,
                aggregate.calls.total(),
                aggregate.programs,
                aggregate.calls.concrete,
                aggregate.calls.generic,
                aggregate.calls.erased
            ),
        );
    }
    out.push('\n');
    if report.inputs.is_empty() {
        return out;
    }
    render_destinations(&mut out, report);
    render_erased_implementations(&mut out, report);
    render_type_arguments(&mut out, report);
    render_unknown(&mut out, report);
    if !functions.is_empty() {
        render_calls(&mut out, report, functions);
    }
    out
}

/// The destination against the implementation, then the kinds of call.
fn render_destinations(out: &mut String, report: &CallAttributionReport) {
    let mut destinations: BTreeMap<(&str, Typedness), ByEntered> = BTreeMap::new();
    let mut kinds: BTreeMap<(&str, CallKind), ByEntered> = BTreeMap::new();
    let mut uncounted: BTreeMap<(&str, CallKind), ByEntered> = BTreeMap::new();
    for record in &report.calls {
        let section = record.section.as_str();
        let entered = Entered::of(&record.call.target);
        if let Some(class) = record.call.counted {
            let destination = destinations.entry((section, class)).or_default();
            bump(destination, entered, 1);
        }
        let by_kind = if record.call.counted.is_some() {
            &mut kinds
        } else {
            &mut uncounted
        };
        bump(
            by_kind.entry((section, record.call.kind)).or_default(),
            entered,
            1,
        );
    }
    out.push_str(
        "## Destination and implementation\n\n\
         Rows are the typedness report's class of the call; columns, the implementation it \
         enters. `Erased instance` is a typed definition entered with an erased type argument; \
         `Erased`, a definition whose own signature is erased; `Not known`, a function value \
         whose definition was not found, which says nothing about its types.\n\n",
    );
    render_matrix(
        out,
        "Files | Destination",
        2,
        &destinations,
        |(section, class)| format!("{section} | {}", kebab(class)),
    );
    out.push_str("## Kinds of call\n\n");
    render_matrix(out, "Files | Kind", 2, &kinds, |(section, kind)| {
        format!("{section} | {}", kebab(kind))
    });
    if !uncounted.is_empty() {
        out.push_str("## Calls the typedness report does not count\n\n");
        render_matrix(out, "Files | Kind", 2, &uncounted, |(section, kind)| {
            format!("{section} | {}", kebab(kind))
        });
    }
}

/// The calls entering one erased implementation.
#[derive(Default)]
struct Entrants {
    /// Calls entering it.
    calls: usize,
    /// Those the typedness report counts as concrete or generic.
    typed_destination: usize,
}

/// The implementations entered erased, most entered first.
fn render_erased_implementations(out: &mut String, report: &CallAttributionReport) {
    let mut stages: BTreeMap<(&str, CauseStage), ByEntered> = BTreeMap::new();
    let mut implementations: BTreeMap<(&str, &str, &str, &str), Entrants> = BTreeMap::new();
    for record in &report.calls {
        let CallTarget::Known(implementation) = &record.call.target else {
            continue;
        };
        let (Some(cause), Some(counted)) = (&implementation.cause, record.call.counted) else {
            continue;
        };
        let section = record.section.as_str();
        bump(
            stages.entry((section, cause.stage)).or_default(),
            Entered::of(&record.call.target),
            1,
        );
        let entrants = implementations
            .entry((
                section,
                &implementation.name,
                implementation.file.as_deref().unwrap_or("-"),
                &cause.detail,
            ))
            .or_default();
        entrants.calls = entrants.calls.saturating_add(1);
        if counted != Typedness::Erased {
            entrants.typed_destination = entrants.typed_destination.saturating_add(1);
        }
    }
    if stages.is_empty() {
        return;
    }
    out.push_str(
        "## Where the type was lost first\n\n\
         Counted calls entering an erased implementation or instance, by the stage that decided \
         the first erased part of its signature.\n\n",
    );
    render_matrix(out, "Files | Stage", 2, &stages, |(section, stage)| {
        format!("{section} | {}", kebab(stage))
    });
    let mut rows = implementations.into_iter().collect::<Vec<_>>();
    rows.sort_by_key(|(_, entrants)| std::cmp::Reverse(entrants.calls));
    out.push_str(
        "## Erased implementations\n\n\
         `Typed destination` calls read as typed in the typedness report.\n\n\
         | Files | Implementation | Defined in | Calls | Typed destination | First reason |\n\
         | --- | --- | --- | ---: | ---: | --- |\n",
    );
    for ((section, name, file, cause), entrants) in rows.iter().take(LISTED) {
        push_fmt(
            out,
            format_args!(
                "| {section} | `{}` | {} | {} | {} | {} |\n",
                escape_cell(name),
                escape_cell(file),
                entrants.calls,
                entrants.typed_destination,
                escape_cell(cause)
            ),
        );
    }
    let rest = rows.iter().skip(LISTED).collect::<Vec<_>>();
    if !rest.is_empty() {
        push_fmt(
            out,
            format_args!(
                "| | {} more | | {} | {} | |\n",
                rest.len(),
                rest.iter()
                    .map(|(_, entrants)| entrants.calls)
                    .sum::<usize>(),
                rest.iter()
                    .map(|(_, entrants)| entrants.typed_destination)
                    .sum::<usize>()
            ),
        );
    }
    out.push('\n');
}

/// What the source gives a type parameter against what the call enters it at.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Agreement<'report> {
    /// The call enters it at the source's type.
    Same,
    /// The call enters it at the wider type its destination asks for.
    Destination,
    /// The destination asks for a wider type, and the call keeps its own for
    /// this reason.
    KeptFromDestination(&'report str),
    /// The call enters it at another typed argument.
    AnotherType,
    /// The source's type is typed, and the call enters it erased.
    EnteredErased,
    /// The implementation is not generic over it.
    NotGeneric,
    /// The source's type is not known, for this reason.
    NotStated(&'report str),
}

impl<'report> Agreement<'report> {
    /// How `argument` compares; `None` where the receiver's type gives it, not
    /// the call.
    fn of(argument: &'report TypeArgument) -> Option<Self> {
        let stated = argument.stated.as_ref()?;
        if let StatedArgument::Unresolved(reason) = stated {
            return Some(Self::NotStated(reason));
        }
        match &argument.destination {
            Some(DestinationArgument::Taken(_)) => return Some(Self::Destination),
            Some(DestinationArgument::Kept { reason, .. }) => {
                return Some(Self::KeptFromDestination(reason));
            }
            _ => {}
        }
        let entered = &argument.ty;
        Some(if !argument.lifted {
            Self::NotGeneric
        } else if matches!(stated, StatedArgument::Type(source) if source.rust == entered.rust) {
            Self::Same
        } else if entered.typedness == Typedness::Erased {
            Self::EnteredErased
        } else {
            Self::AnotherType
        })
    }

    /// The row's text.
    fn label(&self) -> String {
        match self {
            Self::Same => "entered at the source's type".to_owned(),
            Self::Destination => {
                "entered at its destination's wider type, because every argument enters by \
                 wrapping"
                    .to_owned()
            }
            Self::KeptFromDestination(reason) => {
                format!("its destination asks for a wider type, not taken: {reason}")
            }
            Self::AnotherType => "entered at another type".to_owned(),
            Self::EnteredErased => "entered erased".to_owned(),
            Self::NotGeneric => "the implementation is not generic over it".to_owned(),
            Self::NotStated(reason) => format!("not known: {reason}"),
        }
    }
}

/// Every type parameter of a called implementation, by how the source's type
/// argument compares with the one the call enters it at.
fn render_type_arguments(out: &mut String, report: &CallAttributionReport) {
    let mut rows: BTreeMap<(&str, Agreement<'_>), usize> = BTreeMap::new();
    for record in &report.calls {
        let CallTarget::Known(implementation) = &record.call.target else {
            continue;
        };
        for agreement in implementation
            .type_arguments
            .iter()
            .filter_map(Agreement::of)
        {
            bump(&mut rows, (record.section.as_str(), agreement), 1);
        }
    }
    if rows.is_empty() {
        return;
    }
    out.push_str(
        "## Type arguments\n\n\
         What the source's checker gives each type parameter of the implementation, against what \
         the call enters it at.\n\n\
         | Files | Type argument | Count |\n| --- | --- | ---: |\n",
    );
    for ((section, agreement), count) in rows {
        push_fmt(
            out,
            format_args!("| {section} | {} | {count} |\n", agreement.label()),
        );
    }
    out.push('\n');
}

/// Why no implementation is known, most frequent first.
fn render_unknown(out: &mut String, report: &CallAttributionReport) {
    let mut reasons: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for record in &report.calls {
        if record.call.counted.is_some()
            && let CallTarget::Unknown { reason } = &record.call.target
        {
            bump(&mut reasons, (record.section.as_str(), reason.as_str()), 1);
        }
    }
    if reasons.is_empty() {
        return;
    }
    let mut rows = reasons.into_iter().collect::<Vec<_>>();
    rows.sort_by_key(|(_, calls)| std::cmp::Reverse(*calls));
    out.push_str(
        "## Calls with no known implementation\n\n\
         | Files | The called value | Calls |\n| --- | --- | ---: |\n",
    );
    for ((section, reason), calls) in rows.iter().take(LISTED) {
        push_fmt(
            out,
            format_args!("| {section} | {} | {calls} |\n", escape_cell(reason)),
        );
    }
    let rest = rows.iter().skip(LISTED).collect::<Vec<_>>();
    if !rest.is_empty() {
        push_fmt(
            out,
            format_args!(
                "| | {} more | {} |\n",
                rest.len(),
                rest.iter().map(|(_, calls)| calls).sum::<usize>()
            ),
        );
    }
    out.push('\n');
}

/// Every call made by or entering `functions`.
fn render_calls(out: &mut String, report: &CallAttributionReport, functions: &[String]) {
    out.push_str(
        "## Calls\n\n\
         | Call | In | Kind | Arguments | Destination | Enters | Signature | First reason |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for record in &report.calls {
        let call = &record.call;
        if !concerns(call, functions) {
            continue;
        }
        let position = match (record.line, record.column) {
            (Some(line), Some(column)) => format!("{}:{line}:{column}", call.file),
            _ => call.file.clone(),
        };
        let arguments = call
            .arguments
            .iter()
            .map(|argument| argument.rust.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let destination = call.result.as_ref().map_or("-", |result| &result.rust);
        let (enters, signature, cause) = match &call.target {
            CallTarget::Known(implementation) => {
                let parameters = implementation
                    .parameters
                    .iter()
                    .map(|slot| format!("{}: {}", slot.name, slot.ty.rust))
                    .collect::<Vec<_>>()
                    .join(", ");
                let type_arguments = implementation
                    .type_arguments
                    .iter()
                    .filter(|argument| argument.lifted)
                    .map(|argument| format!("{} = {}", argument.parameter, argument.ty.rust))
                    .collect::<Vec<_>>();
                let at = if type_arguments.is_empty() {
                    String::new()
                } else {
                    format!(" at {}", type_arguments.join(", "))
                };
                (
                    format!(
                        "`{}` ({})",
                        implementation.name,
                        Entered::of(&call.target).label().to_lowercase()
                    ),
                    format!("`({parameters}) -> {}{at}`", implementation.result.ty.rust),
                    implementation
                        .cause
                        .as_ref()
                        .map_or_else(String::new, |cause| {
                            format!("{}: {}", kebab(cause.stage), cause.detail)
                        }),
                )
            }
            CallTarget::Runtime { operation } => (
                format!("runtime {operation}"),
                "-".to_owned(),
                String::new(),
            ),
            CallTarget::Unknown { reason } => {
                ("not known".to_owned(), "-".to_owned(), reason.clone())
            }
            _ => Default::default(),
        };
        push_fmt(
            out,
            format_args!(
                "| {} | {} | {}{} | `{}` | `{}` | {} | {} | {} |\n",
                escape_cell(&position),
                escape_cell(&call.owner),
                kebab(call.kind),
                if call.handled { ", handled" } else { "" },
                escape_cell(&arguments),
                escape_cell(destination),
                escape_cell(&enters),
                escape_cell(&signature),
                escape_cell(&cause),
            ),
        );
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A breakdown that explains another number than the typedness report's is
    /// refused, naming the file: a file measured but not attributed too.
    #[test]
    fn a_breakdown_that_does_not_add_up_is_an_error() {
        let mut counts = smelt_codegen_rust::TypednessCounts::default();
        counts.calls = KindCounts::new(1, 0, 0);
        let mut measured = TypednessMeasurement::default();
        assert_eq!(reconcile(&[], &measured), Ok(KindCounts::default()));
        measured.files.insert("src/a.ts".to_owned(), counts);
        let refused = reconcile(&[], &measured);
        assert!(
            matches!(&refused, Err(error) if error.contains("`src/a.ts`")),
            "{refused:?}"
        );
    }
}
