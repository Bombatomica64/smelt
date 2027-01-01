//! The textual scan: walking generated `.rs` files, counting `SmeltUnknown`
//! occurrences per category and grouping them by normalized line shape.

use super::classify::{
    AdapterBody, LineSite, PreludeBoundary, classify_occurrences, classify_program_occurrences,
};
use super::scope::{erased_token_spans, is_python_token};
use super::{Category, ShapeGroup, UnknownReport, display_path};
use crate::{
    CliResult,
    report::{SchemaVersion, bump},
};
use std::{collections::BTreeMap, path::PathBuf};

/// Identity of one shape group: its category and normalized line pattern.
type ShapeKey = (Category, String);

/// Result of scanning a corpus: the serializable report plus a per-file
/// avoidable-erasure tally used to name top offenders in a regression message.
///
/// The per-file tally is deliberately kept out of [`UnknownReport`] so the
/// checked-in baseline JSON stays small and stable across large corpora (a
/// per-file map would add one entry per generated file).
pub(super) struct ScanResult {
    /// The serializable, checked-in report.
    pub(super) report: UnknownReport,
    /// Avoidable-erasure occurrences keyed by displayed file path.
    pub(super) avoidable_by_file: BTreeMap<String, usize>,
    /// The source each generated module file lowers (its header), keyed like
    /// [`Self::avoidable_by_file`]; the crate root has none.
    pub(super) source_by_file: BTreeMap<String, String>,
    /// A module file that does not name its source, if there is one.
    pub(super) unnamed_module: Option<String>,
}

/// Scan every file, tallying `SmeltUnknown` occurrences per shape and category.
pub(super) fn scan_files(files: &[PathBuf]) -> CliResult<ScanResult> {
    let mut occurrences: BTreeMap<ShapeKey, usize> = BTreeMap::new();
    let mut file_sets: BTreeMap<ShapeKey, usize> = BTreeMap::new();
    let mut examples: BTreeMap<ShapeKey, String> = BTreeMap::new();
    let mut category_totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut avoidable_by_file: BTreeMap<String, usize> = BTreeMap::new();
    let mut source_by_file: BTreeMap<String, String> = BTreeMap::new();
    let mut unnamed_module = None;
    let mut total = 0usize;
    let mut python_totals: BTreeMap<String, usize> = BTreeMap::new();

    // Resolve the current directory once so `file:line` examples are recorded
    // relative to it, keeping committed baselines portable across machines.
    let cwd = std::env::current_dir().ok();
    for file in files {
        let text = std::fs::read_to_string(file)
            .map_err(|error| format!("failed to read `{}`: {error}", file.display()))?;
        let display = display_path(file, cwd.as_deref());
        let mut boundary = PreludeBoundary::of(&text);
        if let Some(source) = text
            .lines()
            .take_while(|line| line.starts_with("//"))
            .find_map(|line| line.strip_prefix(smelt_codegen_rust::MODULE_SOURCE_HEADER))
        {
            source_by_file.insert(display.clone(), source.to_owned());
        } else if matches!(boundary, PreludeBoundary::Module) {
            unnamed_module = Some(display.clone());
        }
        // Track which shapes appeared in this file to count distinct files.
        let mut seen_here: std::collections::BTreeSet<ShapeKey> = std::collections::BTreeSet::new();
        let mut adapter = AdapterBody::default();
        for (index, line) in text.lines().enumerate() {
            let site = boundary.advance(index, line);
            let in_adapter = adapter.advance(line);
            if count_value_erasures(line) == 0 {
                continue;
            }
            let erased = strip_annotation_spellings(line);
            let categories = line_categories(site, in_adapter, &erased);
            for (span, category) in erased_token_spans(&erased).iter().zip(&categories) {
                if is_python_token(&erased, span) {
                    bump(&mut python_totals, category.as_str().to_owned(), 1);
                }
            }
            let shape = normalize_line(line);
            for category in Category::ALL {
                let count = categories.iter().filter(|&&each| each == category).count();
                if count == 0 {
                    continue;
                }
                let key = (category, shape.clone());
                bump(&mut occurrences, key.clone(), count);
                bump(&mut category_totals, category.as_str().to_owned(), count);
                if category == Category::AvoidableErasure {
                    bump(&mut avoidable_by_file, display.clone(), count);
                }
                total = total.saturating_add(count);
                examples
                    .entry(key.clone())
                    .or_insert_with(|| format!("{display}:{}", index.saturating_add(1)));
                seen_here.insert(key);
            }
        }
        for key in seen_here {
            bump(&mut file_sets, key, 1);
        }
    }

    let mut shapes: Vec<ShapeGroup> = occurrences
        .into_iter()
        .map(|((category, shape), count)| {
            let key = (category, shape.clone());
            ShapeGroup {
                category,
                shape,
                occurrences: count,
                files: file_sets.get(&key).copied().unwrap_or(0),
                example: examples.get(&key).cloned().unwrap_or_default(),
            }
        })
        .collect();
    // Most frequent first; ties broken by category then shape for stability.
    shapes.sort_by(|left, right| {
        right
            .occurrences
            .cmp(&left.occurrences)
            .then(left.category.cmp(&right.category))
            .then(left.shape.cmp(&right.shape))
    });

    Ok(ScanResult {
        report: UnknownReport {
            version: SchemaVersion::CURRENT,
            files_scanned: files.len(),
            total,
            category_totals,
            python_totals,
            shapes,
            erasure: None,
        },
        avoidable_by_file,
        source_by_file,
        unnamed_module,
    })
}

/// The category of each counted erased token on one line (already stripped of
/// annotation spellings), given where the line sits.
///
/// Prelude lines and generated adapter bodies are classified whole: every
/// token there is scaffolding or the adapter's own crossing. Other program
/// lines are classified token by token ([`classify_occurrences`]).
fn line_categories(site: LineSite, in_adapter: bool, erased: &str) -> Vec<Category> {
    let whole_line = |category| vec![category; erased_token_spans(erased).len()];
    match site {
        LineSite::Prelude => whole_line(Category::RuntimePrelude),
        LineSite::Program {
            in_prelude_helper: false,
        }
        | LineSite::ProgramByProvenance
            if in_adapter =>
        {
            whole_line(Category::LegitimateBoundary)
        }
        LineSite::Program { in_prelude_helper } => classify_occurrences(erased, in_prelude_helper),
        LineSite::ProgramByProvenance => classify_program_occurrences(erased),
    }
}

/// Count the `SmeltUnknown` occurrences on a line that represent *erased values*,
/// excluding pure type-annotation spellings that carry no additional erasure
/// signal.
///
/// # Why annotation tokens are excluded
///
/// The metric measures how many *values* fall back to the erased tagged union,
/// not how many times the `SmeltUnknown` identifier is typed. Generated
/// functions being fallible adds two purely syntactic spellings that would
/// inflate the raw token count without erasing a single additional value:
///
/// - Return sites gained a `Ok::<SmeltUnknown, Box<dyn std::error::Error>>(expr)`
///   turbofish where a bare `expr` stood before — one extra `SmeltUnknown` token
///   per fallible return that annotates the `Result` `Ok` arm, not a new value.
/// - Some erased closures gained an explicit typed signature
///   (`... -> Result<SmeltUnknown, Box<dyn std::error::Error>>`) where an already
///   erased `SmeltErasedFunction` literal stood before; the `SmeltUnknown` inside
///   that return annotation is type spelling, not a distinct erased value.
///
/// Wrapping a function in `Result` for fallibility must be **count-neutral**: the
/// erased value it returns is already counted at its construction site, so these
/// annotation spellings are stripped before counting. The strip is deterministic
/// (exact spellings only) so the tally stays stable and diffable across runs.
///
/// # Erased callables
///
/// A value erased to the dedicated callable carrier `SmeltErasedFunction`
/// (the Rust type of a TypeScript `any`-typed or `(...args: unknown[]) =>
/// unknown` function value) is as erased as a `SmeltUnknown`: its parameter
/// and return types are gone. Each `SmeltErasedFunction` token counts as one
/// erased value, classified by the same line rules (its construction is the
/// boundary `SmeltErasedFunction { callback: .. }`, its storage avoidable).
/// Before 2026-11 the scan counted `SmeltUnknown` only, so those values were
/// invisible to the ratchet (method change recorded in
/// `blocker-logs/smelt-unknown-report.md`).
pub(super) fn count_value_erasures(line: &str) -> usize {
    erased_token_spans(&strip_annotation_spellings(line)).len()
}

/// Strip fallibility-wrapping type-annotation spellings from a line so their
/// `SmeltUnknown` tokens are not counted as erased values. See
/// [`count_value_erasures`] for the rationale.
///
/// Only exact, unambiguous spellings are rewritten so the transform is
/// deterministic and never accidentally hides a genuine erased value:
/// - the `Ok::<SmeltUnknown, Box<dyn std::error::Error>>` return turbofish loses
///   its annotation entirely (`Ok`);
/// - the `-> Result<SmeltUnknown, Box<dyn std::error::Error>>` return annotation
///   has its `SmeltUnknown` replaced with `()` so the surrounding shape is
///   preserved while the token no longer counts.
pub(super) fn strip_annotation_spellings(line: &str) -> String {
    line.replace("Ok::<SmeltUnknown, Box<dyn std::error::Error>>", "Ok")
        .replace(
            "-> Result<SmeltUnknown, Box<dyn std::error::Error>>",
            "-> Result<(), Box<dyn std::error::Error>>",
        )
}

/// Normalize a line into a stable shape so structurally identical call sites
/// collapse onto one group.
///
/// Erased per-site specifics:
/// - string/char literals become `"S"` / `'C'`;
/// - runs of ASCII digits become `N`;
/// - leading indentation is stripped and internal whitespace runs collapse to a
///   single space, so formatting differences never split a group.
///
/// Identifiers are intentionally *kept*: the surrounding identifiers (e.g.
/// `Vec<SmeltUnknown>`, `SmeltUnknown::Number`) are the informative part of the
/// shape, so unlike the probe normalizer this does not blank them out.
pub(super) fn normalize_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.trim().chars().peekable();
    let mut last_was_space = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                out.push_str("\"S\"");
                // Skip the string body, honoring escapes.
                while let Some(inner) = chars.next() {
                    match inner {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
                last_was_space = false;
            }
            '\'' => {
                out.push_str("'C'");
                while let Some(inner) = chars.next() {
                    match inner {
                        '\\' => {
                            chars.next();
                        }
                        '\'' => break,
                        _ => {}
                    }
                }
                last_was_space = false;
            }
            digit if digit.is_ascii_digit() => {
                out.push('N');
                while chars.peek().is_some_and(char::is_ascii_digit) {
                    chars.next();
                }
                last_was_space = false;
            }
            space if space.is_whitespace() => {
                if !last_was_space {
                    out.push(' ');
                    last_was_space = true;
                }
            }
            other => {
                out.push(other);
                last_was_space = false;
            }
        }
    }
    out.trim().to_owned()
}
