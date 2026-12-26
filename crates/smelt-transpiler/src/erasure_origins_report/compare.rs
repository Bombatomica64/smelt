//! Two runs of the report, compared.
//!
//! The uses of the two runs are matched by what they are (input, file, owner,
//! kind and name), not by line, so an edit above one does not make it another.
//! Of the uses behind a cause that got smaller, those that are gone got a type
//! or are no longer written; those that are still there have another cause now,
//! and are reported as moved, so removing a cause is never credited with more
//! than it gave.
//!
//! An earlier run of which only a `smelt-typedness.json` is left has totals and
//! no causes: only the totals are compared.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;
use smelt_codegen_rust::{KindCounts, UseKind};

use super::{Cause, ErasureOriginsReport, OriginRecord, kebab};
use crate::{
    CliResult,
    report::{self, ReportFormat, Schema, SchemaVersion, bump, escape_cell, push_fmt},
    typedness_report::{self, TypednessReport},
};

/// An earlier run.
enum Before {
    /// This report.
    Origins(Box<ErasureOriginsReport>),
    /// A sidecar.
    Totals(Box<TypednessReport>),
}

/// The difference between two runs.
#[derive(Debug, Serialize)]
struct Comparison {
    /// Format version.
    version: SchemaVersion<Self>,
    /// Whether the earlier run records totals only.
    totals_only: bool,
    /// The inputs of either run.
    inputs: BTreeMap<String, InputChange>,
    /// The causes whose counted uses changed, the largest change first.
    causes: Vec<CauseChange>,
    /// The first losses whose counted uses changed, the largest change first.
    origins: Vec<OriginChange>,
    /// Counted uses that are erased in both runs for another cause.
    moved: Vec<Moved>,
}

impl Schema for Comparison {
    const NAME: &'static str = "erasure origins comparison";
    const VERSION: u32 = 1;
}

/// What changed in one input.
#[derive(Debug, Default, Serialize)]
struct InputChange {
    /// Whether both runs read the same source texts; absent when one of them
    /// does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    same_sources: Option<bool>,
    /// The counts by section and kind; one run's are absent where it has no
    /// such section.
    sections: BTreeMap<String, BTreeMap<UseKind, CountChange>>,
}

/// The uses of one kind in both runs.
#[derive(Clone, Copy, Debug, Default, Serialize)]
struct CountChange {
    /// In the earlier one.
    before: Option<KindCounts>,
    /// In this one.
    after: Option<KindCounts>,
}

/// The counted uses behind one cause in both runs.
#[derive(Debug, Serialize)]
struct CauseChange {
    /// The cause.
    #[serde(flatten)]
    cause: Cause,
    /// In the earlier run.
    before: usize,
    /// In this one.
    after: usize,
}

/// What makes two origins of two runs the same: everything but the line.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Place {
    /// The input.
    input: String,
    /// The file.
    file: String,
    /// The owner.
    owner: String,
    /// The subject.
    subject: String,
    /// The cause.
    #[serde(flatten)]
    cause: Cause,
}

/// The counted uses behind one first loss in both runs.
#[derive(Debug, Serialize)]
struct OriginChange {
    /// The loss.
    #[serde(flatten)]
    place: Place,
    /// In the earlier run.
    before: usize,
    /// In this one.
    after: usize,
}

/// Uses that are erased for another cause than before.
#[derive(Debug, Serialize)]
struct Moved {
    /// The cause they had.
    from: Cause,
    /// The cause they have.
    to: Cause,
    /// How many.
    uses: usize,
}

/// Compare `after` with the run recorded at `path`, and render the difference.
///
/// # Errors
///
/// When the file is neither this report nor a typedness sidecar.
pub(super) fn compare(
    after: &ErasureOriginsReport,
    path: &Path,
    format: ReportFormat,
) -> CliResult<String> {
    let comparison = match load(path)? {
        Before::Origins(before) => Comparison::of(&before, after),
        Before::Totals(before) => Comparison::of_totals(&before, after),
    };
    Ok(match format {
        ReportFormat::Json => {
            let mut text = serde_json::to_string_pretty(&comparison)?;
            text.push('\n');
            text
        }
        ReportFormat::Markdown => comparison.markdown(),
    })
}

/// Read the earlier run at `path`.
fn load(path: &Path) -> CliResult<Before> {
    let name = path.display();
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read the earlier run `{name}`: {error}"))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("the earlier run `{name}` is not JSON: {error}"))?;
    if value.get("programs").is_some() {
        return Ok(Before::Totals(Box::new(typedness_report::load_sidecar(
            path,
        )?)));
    }
    Ok(Before::Origins(Box::new(report::load_json(path, "")?)))
}

/// The counts of `report` by input, section and kind.
fn counts(report: &ErasureOriginsReport) -> BTreeMap<(&str, &str, UseKind), KindCounts> {
    let mut found = BTreeMap::new();
    for (input, summary) in &report.inputs {
        for (section, kinds) in &summary.sections {
            for (kind, counted) in kinds {
                found.insert((input.as_str(), section.as_str(), *kind), *counted);
            }
        }
    }
    found
}

/// The counted uses of `report` behind each of `key`.
fn weigh<Key: Ord>(
    report: &ErasureOriginsReport,
    key: impl Fn(&OriginRecord) -> Key,
) -> BTreeMap<Key, usize> {
    let mut weights = BTreeMap::new();
    for origin in &report.origins {
        bump(&mut weights, key(origin), origin.counted());
    }
    weights
}

/// The keys whose number is not the same in `before` and `after`, with both,
/// the largest difference first.
fn changes<Key: Ord + Clone>(
    before: &BTreeMap<Key, usize>,
    after: &BTreeMap<Key, usize>,
) -> Vec<(Key, usize, usize)> {
    let keys: BTreeSet<&Key> = before.keys().chain(after.keys()).collect();
    let number = |of: &BTreeMap<Key, usize>, key| of.get(key).copied().unwrap_or_default();
    let mut changed: Vec<_> = keys
        .into_iter()
        .map(|key| (key.clone(), number(before, key), number(after, key)))
        .filter(|(_, was, is)| was != is)
        .collect();
    changed.sort_by_key(|(_, was, is)| std::cmp::Reverse(was.abs_diff(*is)));
    changed
}

/// The causes of the counted uses of `report`, by what each use is.
fn causes_of_uses(
    report: &ErasureOriginsReport,
) -> BTreeMap<(&str, &str, &str, UseKind, &str), Vec<Cause>> {
    let mut found: BTreeMap<_, Vec<Cause>> = BTreeMap::new();
    for record in &report.uses {
        let Some(origin) = report.origins.get(record.erased.origin) else {
            continue;
        };
        if record.erased.kind.is_counted() {
            found
                .entry((
                    origin.input.as_str(),
                    record.erased.file.as_str(),
                    record.erased.owner.as_str(),
                    record.erased.kind,
                    record.erased.name.as_str(),
                ))
                .or_default()
                .push(origin.cause());
        }
    }
    found
}

/// The uses erased in both runs whose cause is another one.
fn moved(before: &ErasureOriginsReport, after: &ErasureOriginsReport) -> Vec<Moved> {
    let mut now = causes_of_uses(after);
    let mut found: BTreeMap<(Cause, Cause), usize> = BTreeMap::new();
    for (key, mut was) in causes_of_uses(before) {
        let Some(is) = now.get_mut(&key) else {
            continue;
        };
        // Those with the cause they had are the same uses; of the rest, as many
        // as both runs have got another one.
        was.retain(|cause| {
            let same = is.iter().position(|other| other == cause);
            if let Some(at) = same {
                is.swap_remove(at);
            }
            same.is_none()
        });
        for pair in was.into_iter().zip(is.drain(..)) {
            bump(&mut found, pair, 1);
        }
    }
    let mut listed: Vec<Moved> = found
        .into_iter()
        .map(|((from, to), uses)| Moved { from, to, uses })
        .collect();
    listed.sort_by_key(|entry| std::cmp::Reverse(entry.uses));
    listed
}

impl Comparison {
    /// The difference between two runs of this report.
    fn of(before: &ErasureOriginsReport, after: &ErasureOriginsReport) -> Self {
        let mut inputs: BTreeMap<String, InputChange> = BTreeMap::new();
        for (run, is_after) in [(before, false), (after, true)] {
            for ((input, section, kind), counted) in counts(run) {
                let change = inputs
                    .entry(input.to_owned())
                    .or_default()
                    .sections
                    .entry(section.to_owned())
                    .or_default()
                    .entry(kind)
                    .or_default();
                if is_after {
                    change.after = Some(counted);
                } else {
                    change.before = Some(counted);
                }
            }
        }
        for (input, summary) in &after.inputs {
            let change = inputs.entry(input.clone()).or_default();
            change.same_sources = before
                .inputs
                .get(input)
                .map(|earlier| earlier.intake.sources == summary.intake.sources);
        }
        Self {
            version: SchemaVersion::CURRENT,
            totals_only: false,
            inputs,
            causes: changes(
                &weigh(before, OriginRecord::cause),
                &weigh(after, OriginRecord::cause),
            )
            .into_iter()
            .map(|(cause, was, is)| CauseChange {
                cause,
                before: was,
                after: is,
            })
            .collect(),
            origins: changes(&weigh(before, Place::of), &weigh(after, Place::of))
                .into_iter()
                .map(|(place, was, is)| OriginChange {
                    place,
                    before: was,
                    after: is,
                })
                .collect(),
            moved: moved(before, after),
        }
    }

    /// The difference between the totals of a sidecar and a run: all a sidecar
    /// has. It names no section, so the whole run is compared.
    fn of_totals(before: &TypednessReport, after: &ErasureOriginsReport) -> Self {
        /// The section holding every file.
        const EVERY_FILE: &str = "all files";
        let mut kinds: BTreeMap<UseKind, CountChange> = BTreeMap::new();
        for ((_, _, kind), counted) in counts(after) {
            if kind.is_counted() {
                kinds
                    .entry(kind)
                    .or_default()
                    .after
                    .get_or_insert_default()
                    .merge(counted);
            }
        }
        for (kind, counted) in [
            (UseKind::Value, before.total.values),
            (UseKind::Read, before.total.reads),
            (UseKind::Call, before.total.calls),
        ] {
            kinds.entry(kind).or_default().before = Some(counted);
        }
        let change = InputChange {
            same_sources: None,
            sections: BTreeMap::from([(EVERY_FILE.to_owned(), kinds)]),
        };
        Self {
            version: SchemaVersion::CURRENT,
            totals_only: true,
            inputs: BTreeMap::from([("<total>".to_owned(), change)]),
            causes: Vec::new(),
            origins: Vec::new(),
            moved: Vec::new(),
        }
    }

    /// Render the Markdown report.
    fn markdown(&self) -> String {
        let mut out = String::from("# Erasure origins, compared\n\n");
        if self.totals_only {
            out.push_str("The earlier run records totals only, so no cause can be compared.\n\n");
        }
        for (input, change) in &self.inputs {
            push_fmt(&mut out, format_args!("## `{input}`\n\n"));
            if change.same_sources == Some(false) {
                out.push_str("The sources are not those of the earlier run.\n\n");
            }
            change.table(&mut out);
        }
        self.tables(&mut out);
        out
    }

    /// The tables of causes, first losses and moved uses.
    fn tables(&self, out: &mut String) {
        /// First losses listed.
        const LISTED: usize = 40;
        out.push_str(
            "## Causes\n\n| Stage | Reason | Rule | Before | After |\n| --- | --- | --- | ---: | \
             ---: |\n",
        );
        for change in &self.causes {
            push_fmt(
                out,
                format_args!(
                    "| {} | {} | {} | {} | {} |\n",
                    kebab(change.cause.stage),
                    change.cause.reason,
                    escape_cell(&change.cause.rule),
                    change.before,
                    change.after
                ),
            );
        }
        out.push_str(
            "\n## First losses\n\n| File | Owner | Subject | Rule | Before | After |\n| --- | --- \
             | --- | --- | ---: | ---: |\n",
        );
        for change in self.origins.iter().take(LISTED) {
            push_fmt(
                out,
                format_args!(
                    "| `{}` | {} | {} | {} | {} | {} |\n",
                    change.place.file,
                    escape_cell(&change.place.owner),
                    escape_cell(&change.place.subject),
                    escape_cell(&change.place.cause.rule),
                    change.before,
                    change.after
                ),
            );
        }
        out.push_str(
            "\n## Still erased, for another cause\n\n| Was | Is | Uses |\n| --- | --- | ---: |\n",
        );
        for change in &self.moved {
            push_fmt(
                out,
                format_args!(
                    "| {} | {} | {} |\n",
                    escape_cell(&change.from.rule),
                    escape_cell(&change.to.rule),
                    change.uses
                ),
            );
        }
        out.push('\n');
    }
}

impl InputChange {
    /// The counts of both runs.
    fn table(&self, out: &mut String) {
        out.push_str("| Files | Use | Erased before | Erased after | Uses before | Uses after |\n");
        out.push_str("| --- | --- | ---: | ---: | ---: | ---: |\n");
        let number = |counts: Option<KindCounts>, of: fn(KindCounts) -> usize| {
            counts.map_or_else(|| "-".to_owned(), |known| of(known).to_string())
        };
        for (section, kinds) in &self.sections {
            for (kind, change) in kinds {
                push_fmt(
                    out,
                    format_args!(
                        "| {section} | {} | {} | {} | {} | {} |\n",
                        kebab(kind),
                        number(change.before, |counts| counts.erased),
                        number(change.after, |counts| counts.erased),
                        number(change.before, KindCounts::total),
                        number(change.after, KindCounts::total),
                    ),
                );
            }
        }
        out.push('\n');
    }
}

impl Place {
    /// The place of `origin`.
    fn of(origin: &OriginRecord) -> Self {
        Self {
            input: origin.input.clone(),
            file: origin.origin.file.clone(),
            owner: origin.origin.owner.clone(),
            subject: origin.origin.subject.clone(),
            cause: origin.cause(),
        }
    }
}
