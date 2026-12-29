//! `smelt copies-report`: how many copies a program keeps, and the gate that
//! refuses more.
//!
//! Two counts of the same thing. `places` is what the compiler decided
//! ([`smelt_mir::sharing::Table`]): the places that hand a value on with a copy, by
//! what is in the way of doing without. `written` is what the generated crate says:
//! the `.clone()` calls after its runtime, which also sees a copy that an emitter
//! adds. The one that keeps a string literal is no copy of a value of the program:
//! it stands where the text would be built. A baseline refuses a rise of either, and of how often the places are
//! estimated to run, each for the whole program: between answers that cost the same
//! a copy may sit in another function.

use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize};
use smelt_mir::sharing::{Least, Table};

use crate::{
    CliResult, lowering, pipeline,
    report::{self, GatedOutcome, ReportFormat, Schema, SchemaVersion},
    source_files,
};

/// The copies of one program: the report, and its baseline.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Copies {
    /// Format version.
    version: SchemaVersion<Self>,
    /// Places that hand a value on with a copy, by what is in the way.
    places: BTreeMap<String, usize>,
    /// How often those between variables are estimated to run.
    runs: u64,
    /// The copies the generated program writes.
    written: usize,
}

impl Schema for Copies {
    const NAME: &'static str = "copies report";
    const VERSION: u32 = 1;
}

/// What to measure, and against what.
pub(crate) struct CopiesReportOptions<'a> {
    /// The manifest of the program.
    pub(crate) manifest: &'a Path,
    /// The `src` directory of the crate generated for it.
    pub(crate) source: &'a Path,
    /// Output format.
    pub(crate) format: ReportFormat,
    /// Baseline to compare against.
    pub(crate) baseline: Option<&'a Path>,
    /// Rewrite the baseline unless a count rose.
    pub(crate) update_baseline: bool,
}

/// Measures the program, compares it, and renders the counts.
pub(crate) fn copies_report(options: &CopiesReportOptions<'_>) -> CliResult<GatedOutcome> {
    let measured = Copies {
        version: SchemaVersion::CURRENT,
        written: written(options.source)?,
        ..decided(options.manifest)?
    };
    let baseline: Option<Copies> = match options.baseline {
        Some(path) if path.is_file() || !options.update_baseline => {
            Some(report::load_json(path, "baseline ")?)
        }
        _ => None,
    };
    let risen = baseline
        .as_ref()
        .map_or_else(Vec::new, |known| risen(&measured, known));
    let mut json = serde_json::to_string_pretty(&measured)?;
    json.push('\n');
    if options.update_baseline
        && risen.is_empty()
        && let Some(path) = options.baseline
    {
        report::write_if_changed(path, &json)?;
    }
    Ok(GatedOutcome {
        rendered: match options.format {
            ReportFormat::Json => json,
            ReportFormat::Markdown => markdown(&measured, baseline.as_ref()),
        },
        regression: (!risen.is_empty()).then(|| {
            format!(
                "more copies than the baseline: {}. See docs/sharing.md",
                risen.join(", ")
            )
        }),
    })
}

/// The places that the compiler decides to copy at, as it builds the program.
fn decided(manifest: &Path) -> CliResult<Copies> {
    let config = crate::config_parser::parse_path(manifest)?;
    let krate = lowering::ManifestLowering::for_manifest(&config, manifest)?
        .check()?
        .into_measured()
        .lower()?
        .krate;
    let mir = lowering::lower_to_optimized_mir(&krate)?;
    let shared = smelt_codegen_rust::handle_classes(&mir)?;
    let kind = pipeline::codegen_crate_kind(config.output_kind());
    let library = kind == smelt_codegen_rust::CrateKind::Library;
    let table =
        Table::of(&mir, &shared, library, Least::Sites).ok_or("no answer found for the program")?;
    let copies = table.copies().into_iter();
    Ok(Copies {
        places: copies
            .map(|(obstacle, count)| (format!("{obstacle:?}"), count))
            .collect(),
        runs: table.runs(),
        ..Copies::default()
    })
}

/// The copies written in the program part of the crate at `source`.
fn written(source: &Path) -> CliResult<usize> {
    let files = source_files::discover_rust_files(&[source.to_path_buf()])?;
    if files.is_empty() {
        return Err(format!("no Rust file in `{}`", source.display()).into());
    }
    let mut count = 0_usize;
    for file in files {
        let text = std::fs::read_to_string(&file)?;
        let program = text
            .split_once(smelt_codegen_rust::PRELUDE_END_MARKER)
            .map_or(text.as_str(), |(_, program)| program);
        let copies = program.matches(".clone()").count();
        count = count.saturating_add(copies.saturating_sub(kept_literals(program)));
    }
    Ok(count)
}

/// How many string literals (`smelt_text!("x").clone()`) `program` keeps.
fn kept_literals(program: &str) -> usize {
    program
        .split("smelt_text!(")
        .skip(1)
        .filter(|rest| {
            let mut chars = rest.chars();
            // A list of code units ends at its `]`, a text at its closing quote.
            let end = if chars.next() == Some('"') { '"' } else { ']' };
            while let Some(next) = chars.next() {
                if next == '\\' {
                    chars.next();
                } else if next == end {
                    break;
                }
            }
            chars.as_str().starts_with(").clone()")
        })
        .count()
}

/// The totals of a report, by name.
fn totals(copies: &Copies) -> [(&'static str, u64); 3] {
    let count = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    [
        ("places", count(copies.places.values().sum())),
        ("estimated runs", copies.runs),
        ("written copies", count(copies.written)),
    ]
}

/// The totals above those of `baseline`.
fn risen(measured: &Copies, baseline: &Copies) -> Vec<String> {
    let pairs = totals(measured).into_iter().zip(totals(baseline));
    pairs
        .filter(|((_, now), (_, before))| now > before)
        .map(|((name, now), (_, before))| format!("{name} {before} -> {now}"))
        .collect()
}

/// The report as a table.
fn markdown(measured: &Copies, baseline: Option<&Copies>) -> String {
    let mut out = String::from("| copies | baseline | now |\n| --- | --- | --- |\n");
    let mut row = |name: &str, before: Option<u64>, now: u64| {
        let known = before.map_or_else(|| "-".to_owned(), |count| count.to_string());
        report::push_fmt(&mut out, format_args!("| {name} | {known} | {now} |\n"));
    };
    let before = baseline.map(totals);
    for (index, (name, now)) in totals(measured).into_iter().enumerate() {
        let known = before.as_ref().and_then(|all| all.get(index));
        row(name, known.map(|(_, count)| *count), now);
    }
    let count = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    for (reason, now) in &measured.places {
        let known = baseline.map(|all| all.places.get(reason).copied().unwrap_or(0));
        row(&format!("places: {reason}"), known.map(count), count(*now));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report of `places` for two reasons, `runs` and `written`.
    fn copies(places: [usize; 2], runs: u64, written: usize) -> Copies {
        let names = ["Captured", "UsedAgain"].map(str::to_owned);
        Copies {
            places: names.into_iter().zip(places).collect(),
            runs,
            written,
            ..Copies::default()
        }
    }

    #[test]
    fn a_kept_literal_is_found_past_its_escapes() {
        let program = r#"a(smelt_text!("q\").clone()").clone()); b(smelt_text!("x")); c.clone(); d(smelt_text!([0xD83D]).clone())"#;
        assert_eq!(kept_literals(program), 2);
    }

    #[test]
    fn a_copy_may_change_its_reason() {
        let moved = risen(&copies([3, 1], 10, 7), &copies([2, 2], 10, 7));
        assert_eq!(moved, Vec::<String>::new());
    }

    #[test]
    fn each_total_is_refused_to_rise() {
        let known = copies([2, 2], 10, 7);
        assert_eq!(risen(&copies([2, 3], 10, 7), &known), ["places 4 -> 5"]);
        let more_runs = risen(&copies([2, 1], 11, 7), &known);
        assert_eq!(more_runs, ["estimated runs 10 -> 11"]);
        let more_text = risen(&copies([2, 2], 9, 8), &known);
        assert_eq!(more_text, ["written copies 7 -> 8"]);
    }
}
