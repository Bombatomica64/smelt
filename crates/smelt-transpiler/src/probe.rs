//! `smelt probe` — report how far a manifest transpiles and why it stops.
//!
//! The probe answers the same questions as the external library-probe scripts,
//! but natively: it attempts a whole-crate build, and
//!
//! - on success, optionally runs the generated test suite and reports how many
//!   `cargo test` cases pass/fail;
//! - performs recoverable manifest-aware lowering and enumerates
//!   the distinct blocker classes grouped by [`DiagnosticCategory`].
//!
//! Because each diagnostic carries a category decided in the frontend, the
//! report groups by cause (missing stdlib vs unimplemented lowering vs
//! typed-subset violation) without parsing human-readable message text.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use smelt_specialize::{NodeSpecializationError, PythonSpecializationError};
use smelt_stdlib::DiagnosticCategory;

use crate::config::Config;
use crate::report::{ReportFormat, bump, escape_cell, push_fmt};
use crate::source_files::{discover_source_files, names_source_file};
use crate::{CliResult, lowering, pipeline, test_report};

/// Options controlling a probe run.
pub(crate) struct ProbeOptions<'a> {
    /// Parsed manifest configuration.
    pub(crate) config: &'a Config,
    /// Path to the manifest, used to resolve relative source roots.
    pub(crate) manifest_path: &'a Path,
    /// When the crate transpiles, also run the generated `cargo test` suite.
    pub(crate) run_tests: bool,
    /// Report serialization format.
    pub(crate) format: ReportFormat,
    /// What the whole-crate build does with type-checker errors.
    pub(crate) type_errors: crate::type_gate::TypeErrorPolicy,
}

/// One blocker class: a category plus a normalized message shape, with counts.
#[derive(Debug, Serialize)]
struct BlockerGroup {
    /// Coarse cause of the blocker.
    category: DiagnosticCategory,
    /// Stable per-site diagnostic code.
    code: String,
    /// Message with quoted specifics and Debug payloads erased, so distinct
    /// identifiers and AST dumps collapse onto one class.
    shape: String,
    /// Total occurrences across all scanned files.
    occurrences: usize,
    /// Number of distinct files in which the class appears.
    files: usize,
    /// One source file where the class first appeared, to locate it from the
    /// report without re-running the scan.
    example_file: String,
    /// Full unnormalized first-seen message, recorded only when normalization
    /// elided detail (so the readable table and the raw AST stay separate).
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

/// Generated test outcome when the crate transpiles.
#[derive(Debug, Serialize)]
struct TestOutcome {
    /// Number of passing generated `cargo test` cases.
    passed: usize,
    /// Number of failing generated `cargo test` cases.
    failed: usize,
}

/// Where the whole-crate build stopped when it did not produce a crate.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AbortSite {
    /// The first source file named by the build error.
    File(String),
    /// The program's definition-time code did not run in its host, before any
    /// file was lowered; holds the host's own error (a missing dependency, no
    /// sandbox).
    Specialization(String),
    /// The frontend panicked; no file is attributable.
    FrontendPanic,
    /// The build error named no source file.
    Unknown,
}

impl AbortSite {
    /// Where the build error `error` says the build stopped.
    ///
    /// A specialization failure is recognized by its type: its text is the
    /// host's traceback, whose paths are the interpreter's own files.
    fn of_error(error: &(dyn std::error::Error + 'static)) -> Self {
        let message = error.to_string();
        if error.is::<PythonSpecializationError>() || error.is::<NodeSpecializationError>() {
            return Self::Specialization(host_error_line(&message).to_owned());
        }
        first_abort_file(&message).map_or(Self::Unknown, Self::File)
    }

    /// The `abort_file` JSON value: absent for [`AbortSite::Unknown`], which
    /// keeps the pre-enum JSON shape (the field was skipped when `None`).
    fn json_value(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::File(file) => Some(file.into()),
            Self::Specialization(reason) => Some(format!("(specialization: {reason})").into()),
            Self::FrontendPanic => Some("(frontend panic)".into()),
            Self::Unknown => None,
        }
    }

    /// The abort site as the Markdown report names it.
    fn display(&self) -> Cow<'_, str> {
        self.json_value().unwrap_or_else(|| "(unknown)".into())
    }
}

/// Verdict of the whole-crate build.
#[derive(Debug)]
enum Verdict {
    /// A Rust crate was emitted.
    Transpiled {
        /// Generated test counts, when `--run-tests` asked for them.
        tests: Option<TestOutcome>,
    },
    /// The build failed.
    Aborted {
        /// Where the build stopped.
        at: AbortSite,
    },
}

impl Verdict {
    /// Classify the outcome of the whole-crate build, caught for panics.
    fn of_build(build: std::thread::Result<CliResult<()>>) -> Self {
        match build {
            Ok(Ok(())) => Self::Transpiled { tests: None },
            Ok(Err(error)) => Self::Aborted {
                at: AbortSite::of_error(error.as_ref()),
            },
            Err(_panic) => Self::Aborted {
                at: AbortSite::FrontendPanic,
            },
        }
    }
}

impl Serialize for Verdict {
    /// Serialize as the flat `transpiled` / `abort_file` / `tests` fields the
    /// probe JSON has always carried, so existing consumers keep working.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        /// Wire shape of a [`Verdict`].
        #[derive(Serialize)]
        struct Wire<'verdict> {
            /// Whether the whole-crate build produced a Rust crate.
            transpiled: bool,
            /// First file the whole-crate build aborted on, when known.
            #[serde(skip_serializing_if = "Option::is_none")]
            abort_file: Option<Cow<'verdict, str>>,
            /// Generated test counts, when the crate transpiled and tests ran.
            #[serde(skip_serializing_if = "Option::is_none")]
            tests: Option<&'verdict TestOutcome>,
        }
        let wire = match self {
            Self::Transpiled { tests } => Wire {
                transpiled: true,
                abort_file: None,
                tests: tests.as_ref(),
            },
            Self::Aborted { at } => Wire {
                transpiled: false,
                abort_file: at.json_value(),
                tests: None,
            },
        };
        wire.serialize(serializer)
    }
}

/// Structured probe result, serialized directly for `--format json`.
#[derive(Debug, Serialize)]
struct ProbeResult {
    /// Project name from the manifest.
    project: String,
    /// Whole-crate build verdict, flattened into `transpiled`, `abort_file`
    /// and `tests`.
    #[serde(flatten)]
    verdict: Verdict,
    /// Number of source files scanned for blockers.
    files_scanned: usize,
    /// Number of scanned files with at least one blocker.
    files_with_blockers: usize,
    /// Per-category occurrence counts across all scanned files.
    category_counts: BTreeMap<String, usize>,
    /// Distinct blocker classes, most frequent first.
    blockers: Vec<BlockerGroup>,
}

/// Run a probe and render the report in the requested format.
pub(crate) fn probe_report(options: &ProbeOptions<'_>) -> CliResult<String> {
    let result = run_probe(options)?;
    match options.format {
        ReportFormat::Json => Ok(serde_json::to_string_pretty(&result)?),
        ReportFormat::Markdown => Ok(render_markdown(&result)),
    }
}

/// Attempt the build, scan blockers, and optionally measure tests.
fn run_probe(options: &ProbeOptions<'_>) -> CliResult<ProbeResult> {
    let manifest_dir = options.manifest_path.parent().unwrap_or(Path::new("."));

    // Real-world inputs can panic the frontend; catch panics across the build
    // and per-file scan and report them rather than crashing. Backtraces are
    // silenced for the duration so the report output stays clean.
    let _quiet = lowering::QuietPanics::install();

    // Whole-crate build decides the transpile verdict. A panic counts as a
    // failed transpile attributed to a frontend panic.
    let build = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pipeline::build_rust_crate(options.config, options.manifest_path, options.type_errors)
    }));
    let mut verdict = Verdict::of_build(build);

    // Run the generated test suite when the crate built and tests were asked for.
    if let Verdict::Transpiled { tests } = &mut verdict
        && options.run_tests
    {
        *tests = Some(measure_tests(options.config, manifest_dir)?);
    }

    // Recoverable manifest lowering enumerates every distinct blocker class.
    let files = discover_source_files(options.config, manifest_dir)?;
    let ScanResult {
        occurrences,
        file_sets,
        examples,
        category_counts,
        files_with_blockers,
    } = scan_files(&files, options.config, options.manifest_path)?;

    let mut blockers: Vec<BlockerGroup> = occurrences
        .into_iter()
        .map(|((category, code, shape), count)| {
            let key = (category, code.clone(), shape.clone());
            let file_count = file_sets.get(&key).copied().unwrap_or(0);
            let example = examples.get(&key);
            let example_file = example
                .map(|sample| sample.file.clone())
                .unwrap_or_default();
            // Keep the raw message only when bracket elision actually hid an
            // AST dump or type payload (the shape carries the `…` marker). A
            // quote-only collapse (`` `window` `` -> `` `X` ``) loses nothing
            // worth a detail entry, so those classes stay out of the section.
            let detail = if shape.contains('…') {
                example.map(|sample| sample.message.clone())
            } else {
                None
            };
            BlockerGroup {
                category,
                code,
                shape,
                occurrences: count,
                files: file_count,
                example_file,
                detail,
            }
        })
        .collect();
    // Most frequent classes first; ties broken by affected file count.
    blockers.sort_by(|a, b| {
        b.occurrences
            .cmp(&a.occurrences)
            .then(b.files.cmp(&a.files))
            .then(a.shape.cmp(&b.shape))
    });

    Ok(ProbeResult {
        project: options.config.project_name().to_owned(),
        verdict,
        files_scanned: files.len(),
        files_with_blockers,
        category_counts,
        blockers,
    })
}

/// Identity of a blocker class: category, code, and normalized message shape.
type BlockerKey = (DiagnosticCategory, String, String);

/// First-seen example of a blocker class, used to locate it and to recover the
/// raw (un-normalized) message for the detail section.
struct BlockerExample {
    /// Source file where the class was first observed.
    file: String,
    /// Original, unnormalized diagnostic message.
    message: String,
}

/// Aggregated per-file scan tallies.
struct ScanResult {
    /// Total occurrences per blocker class.
    occurrences: BTreeMap<BlockerKey, usize>,
    /// Distinct file count per blocker class.
    file_sets: BTreeMap<BlockerKey, usize>,
    /// First-seen example per blocker class.
    examples: BTreeMap<BlockerKey, BlockerExample>,
    /// Total occurrences per category (by stable string id).
    category_counts: BTreeMap<String, usize>,
    /// Number of files with at least one blocker.
    files_with_blockers: usize,
}

/// Lower the discovered manifest with shared declaration context and tally blockers.
///
/// Per-file isolation misclassifies valid cyclic imports because TypeScript
/// aliases and class method surfaces are manifest-scoped. The diagnostic
/// collector still recovers file-by-file, but seeds the same declaration pass
/// as a real build so probe counts describe actual compiler blockers.
fn scan_files(
    files: &[std::path::PathBuf],
    config: &Config,
    manifest_path: &Path,
) -> CliResult<ScanResult> {
    let mut occurrences: BTreeMap<BlockerKey, usize> = BTreeMap::new();
    let mut file_sets: BTreeMap<BlockerKey, usize> = BTreeMap::new();
    let mut examples: BTreeMap<BlockerKey, BlockerExample> = BTreeMap::new();
    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut blocked_files = std::collections::BTreeSet::new();
    let mut seen_by_file: BTreeMap<String, std::collections::BTreeSet<BlockerKey>> =
        BTreeMap::new();

    // The blocker scan reports lowering blockers, not type errors: the
    // whole-crate build above already applied the type gate.
    let mut diagnostics = lowering::ManifestLowering::for_blocker_scan(config, manifest_path)?
        .check()?
        .into_measured()
        .diagnostics(None)?;
    diagnostics.sort_by(|left, right| left.file.cmp(&right.file));
    for diagnostic in diagnostics {
        let path = diagnostic.file.clone();
        blocked_files.insert(path.clone());
        let key = (
            diagnostic.category,
            diagnostic.code.to_owned(),
            normalize_message(&diagnostic.message),
        );
        bump(&mut occurrences, key.clone(), 1);
        bump(
            &mut category_counts,
            diagnostic.category.as_str().to_owned(),
            1,
        );
        examples
            .entry(key.clone())
            .or_insert_with(|| BlockerExample {
                file: path.clone(),
                message: diagnostic.message,
            });
        seen_by_file.entry(path).or_default().insert(key);
    }
    for keys in seen_by_file.into_values() {
        for key in keys {
            bump(&mut file_sets, key, 1);
        }
    }

    Ok(ScanResult {
        occurrences,
        file_sets,
        examples,
        category_counts,
        files_with_blockers: blocked_files.len().min(files.len()),
    })
}

/// Run the generated test suite and extract pass/fail counts.
fn measure_tests(config: &Config, manifest_dir: &Path) -> CliResult<TestOutcome> {
    let cargo_manifest = manifest_dir.join(config.output_target()).join("Cargo.toml");
    let report = test_report::rust_test_report(&test_report::RustTestReportOptions {
        cargo_manifest: &cargo_manifest,
        focus: &[],
        guard: &[],
        full: true,
        baseline_report: None,
        include_diagnostics: false,
        suppress_warnings: true,
    })?;
    test_outcome(
        report.full.and_then(|suite| suite.run.counts),
        &cargo_manifest,
    )
}

/// The counts of a generated test run; a run without them means the suite never
/// ran, which must not read as zero failures.
fn test_outcome(
    counts: Option<test_report::TestCounts>,
    cargo_manifest: &Path,
) -> CliResult<TestOutcome> {
    let counts = counts.ok_or_else(|| {
        format!(
            "the generated test suite of `{}` reported no `N passed; M failed` summary, \
             so it did not run",
            cargo_manifest.display()
        )
    })?;
    Ok(TestOutcome {
        passed: counts.passed,
        failed: counts.failed,
    })
}

/// The line of a specialization failure that names the cause: the last one of
/// a Python traceback (the exception), else the first.
fn host_error_line(message: &str) -> &str {
    let mut lines = message.lines().filter(|line| !line.trim().is_empty());
    let first = lines.next().unwrap_or_default();
    if first.ends_with("Traceback (most recent call last):") {
        lines.next_back().unwrap_or(first)
    } else {
        first
    }
}

/// Pull the first `path.ts`/`path.py` out of a build error message.
fn first_abort_file(message: &str) -> Option<String> {
    for token in message.split(['"', '\n', ' ', ':']) {
        if names_source_file(token) {
            let trimmed = token.trim_start_matches("./");
            return Some(trimmed.replace("/./", "/"));
        }
    }
    None
}

/// Normalize a diagnostic message into a stable, short blocker-class key.
///
/// Two kinds of per-site specifics are erased so distinct call sites collapse
/// onto the same class:
///
/// - quoted identifiers (`` `x` `` and `'x'`) become `` `X` `` / `'X'`;
/// - bracketed Debug payloads (`(…)`, `{…}`, `[…]`) — the multi-hundred-line
///   `oxc` AST dumps and `TypeId`/receiver detail that some `not lowered yet`
///   diagnostics append — are replaced by a single elision marker, keeping the
///   variant name that immediately precedes the bracket (e.g.
///   `FunctionExpression(…)`), which is the informative part.
///
/// The full original message is preserved separately for the detail section,
/// so locating the offending source is still possible; see [`BlockerGroup`].
fn normalize_message(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut chars = message.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '`' => {
                out.push_str("`X`");
                for inner in chars.by_ref() {
                    if inner == '`' {
                        break;
                    }
                }
            }
            '\'' => {
                out.push_str("'X'");
                for inner in chars.by_ref() {
                    if inner == '\'' {
                        break;
                    }
                }
            }
            '(' | '{' | '[' => {
                let close = matching_close(ch);
                out.push(ch);
                if skip_bracketed(&mut chars, ch) {
                    out.push('…');
                }
                out.push(close);
            }
            other => out.push(other),
        }
    }
    out
}

/// Return the closing bracket that pairs with an opening one.
const fn matching_close(open: char) -> char {
    match open {
        '(' => ')',
        '{' => '}',
        _ => ']',
    }
}

/// Consume a balanced bracketed group from `chars` after its opening bracket was
/// already read, honoring nesting and skipping over quoted string contents so
/// brackets inside string literals do not unbalance the scan.
///
/// Returns `true` when the group held any content (so the caller can insert an
/// elision marker), and `false` for an empty `()`/`{}`/`[]`.
fn skip_bracketed(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, open: char) -> bool {
    let close = matching_close(open);
    let mut depth = 1usize;
    let mut had_content = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                had_content = true;
                // Skip a double-quoted string body, honoring escapes.
                while let Some(inner) = chars.next() {
                    match inner {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '(' | '{' | '[' => {
                had_content = true;
                depth = depth.saturating_add(1);
            }
            ')' | '}' | ']' if ch == close && depth == 1 => {
                return had_content;
            }
            ')' | '}' | ']' => {
                depth = depth.saturating_sub(1);
            }
            _ => had_content = true,
        }
    }
    had_content
}

/// Render the probe result as Markdown.
fn render_markdown(result: &ProbeResult) -> String {
    let mut out = String::new();
    push_fmt(
        &mut out,
        format_args!("# Probe report: {}\n", result.project),
    );
    out.push('\n');
    match &result.verdict {
        Verdict::Transpiled { tests } => {
            push_fmt(
                &mut out,
                format_args!("- Transpile: **yes** — Rust crate emitted\n"),
            );
            match tests {
                Some(outcome) => {
                    push_fmt(
                        &mut out,
                        format_args!(
                            "- Generated `cargo test`: **{} passed / {} failed**\n",
                            outcome.passed, outcome.failed
                        ),
                    );
                }
                None => {
                    push_fmt(
                        &mut out,
                        format_args!("- Generated `cargo test`: not run (pass `--run-tests`)\n"),
                    );
                }
            }
        }
        Verdict::Aborted { at } => {
            push_fmt(
                &mut out,
                format_args!(
                    "- Transpile: **no** — whole-crate build aborts at `{}`\n",
                    at.display()
                ),
            );
        }
    }
    push_fmt(
        &mut out,
        format_args!(
            "- Files scanned: {} · with blockers: {}\n",
            result.files_scanned, result.files_with_blockers
        ),
    );
    out.push('\n');

    if !result.category_counts.is_empty() {
        push_fmt(&mut out, format_args!("## Blockers by category\n"));
        out.push('\n');
        push_fmt(&mut out, format_args!("| Category | Occurrences |\n"));
        push_fmt(&mut out, format_args!("| --- | ---: |\n"));
        for (category, count) in &result.category_counts {
            push_fmt(&mut out, format_args!("| {category} | {count} |\n"));
        }
        out.push('\n');
    }

    if !result.blockers.is_empty() {
        push_fmt(&mut out, format_args!("## Distinct blocker classes\n"));
        out.push('\n');
        push_fmt(
            &mut out,
            format_args!("| Occurrences | Files | Category | Blocker class | Example |\n"),
        );
        push_fmt(
            &mut out,
            format_args!("| ---: | ---: | --- | --- | --- |\n"),
        );
        for blocker in &result.blockers {
            push_fmt(
                &mut out,
                format_args!(
                    "| {} | {} | {} | {} | `{}` |\n",
                    blocker.occurrences,
                    blocker.files,
                    blocker.category.label(),
                    escape_cell(&blocker.shape),
                    escape_cell(&blocker.example_file)
                ),
            );
        }
        out.push('\n');

        render_blocker_details(&mut out, &result.blockers);
    }
    out
}

/// Render the collapsible detail section listing the full, un-normalized message
/// for every blocker class whose table shape elided an AST dump or type payload.
///
/// The grouped table above stays readable while the raw `oxc` AST and `TypeId`
/// detail needed to pinpoint a site remains one click away, paired with the
/// example file recorded during the scan.
fn render_blocker_details(out: &mut String, blockers: &[BlockerGroup]) {
    let detailed: Vec<&BlockerGroup> = blockers
        .iter()
        .filter(|blocker| blocker.detail.is_some())
        .collect();
    if detailed.is_empty() {
        return;
    }
    push_fmt(out, format_args!("<details>\n"));
    push_fmt(
        out,
        format_args!(
            "<summary>Full messages for {} elided blocker class(es)</summary>\n",
            detailed.len()
        ),
    );
    out.push('\n');
    for blocker in detailed {
        if let Some(detail) = &blocker.detail {
            push_fmt(
                out,
                format_args!("- **{}**\n", escape_inline(&blocker.shape)),
            );
            push_fmt(
                out,
                format_args!("  - Example: `{}`\n", escape_inline(&blocker.example_file)),
            );
            push_fmt(out, format_args!("  - Message:\n"));
            push_fmt(out, format_args!("    ```text\n"));
            for line in detail.lines() {
                push_fmt(out, format_args!("    {line}\n"));
            }
            // `lines()` yields nothing for an empty string, so an empty detail
            // is written as one blank-content line instead of being dropped.
            if detail.lines().next().is_none() {
                push_fmt(out, format_args!("    {detail}\n"));
            }
            push_fmt(out, format_args!("    ```\n"));
        }
    }
    push_fmt(out, format_args!("</details>\n"));
    out.push('\n');
}

/// Flatten newlines so inline text stays on one Markdown line.
fn escape_inline(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quoted identifiers collapse to a shared shape.
    #[test]
    fn normalize_collapses_quoted_specifics() {
        assert_eq!(
            normalize_message("unresolved class `Array`"),
            "unresolved class `X`"
        );
        assert_eq!(
            normalize_message("function 'take' must return"),
            "function 'X' must return"
        );
    }

    /// A multi-line `oxc` AST Debug dump collapses to a short, stable shape that
    /// keeps the leading variant name but elides the giant payload.
    #[test]
    fn normalize_elides_ast_debug_dump() {
        let message = "array element kind is not lowered yet: FunctionExpression(Function { span: Span { start: 1, end: 2 }, name: \"x(\" })";
        assert_eq!(
            normalize_message(message),
            "array element kind is not lowered yet: FunctionExpression(…)"
        );
    }

    /// Differing `TypeId`/receiver detail in parentheses collapses so the two
    /// sites map to one blocker class.
    #[test]
    fn normalize_collapses_type_detail_payloads() {
        let left = normalize_message(
            "conditional expression branches must have the same lowered type (then: Some(List(TypeId(0))), else: Some(List(TypeId(7))))",
        );
        let right = normalize_message(
            "conditional expression branches must have the same lowered type (then: Some(Union([TypeId(3)])), else: Some(List(TypeId(0))))",
        );
        assert_eq!(left, right);
        assert_eq!(
            left,
            "conditional expression branches must have the same lowered type (…)"
        );
    }

    /// A truly empty bracket group is preserved verbatim (no elision marker),
    /// while a group whose only content is a nested bracket still elides.
    #[test]
    fn normalize_elision_tracks_bracket_content() {
        assert_eq!(
            normalize_message("rest: None, items: Vec()"),
            "rest: None, items: Vec()"
        );
        // The inner `[]` counts as content for the outer parentheses.
        assert_eq!(normalize_message("items: Vec([])"), "items: Vec(…)");
    }

    /// Table cells escape pipes and flatten newlines so a row never breaks.
    #[test]
    fn escape_cell_neutralizes_table_breakers() {
        assert_eq!(escape_cell("a | b\nc"), "a \\| b c");
    }

    /// The detail section lists only classes whose shape elided content, fences
    /// the raw message, and records the example file.
    #[test]
    fn detail_section_lists_only_elided_classes() {
        let blockers = vec![
            BlockerGroup {
                category: DiagnosticCategory::Internal,
                code: "smelt::test-elided".to_owned(),
                shape: "kind is not lowered yet: FunctionExpression(…)".to_owned(),
                occurrences: 1,
                files: 1,
                example_file: "src/a.ts".to_owned(),
                detail: Some(
                    "kind is not lowered yet: FunctionExpression(Function { huge: true })"
                        .to_owned(),
                ),
            },
            BlockerGroup {
                category: DiagnosticCategory::Internal,
                code: "smelt::test-plain".to_owned(),
                shape: "call expression is not lowered yet".to_owned(),
                occurrences: 1,
                files: 1,
                example_file: "src/b.ts".to_owned(),
                detail: None,
            },
        ];
        let mut out = String::new();
        render_blocker_details(&mut out, &blockers);
        assert!(out.contains("<details>"), "detail section should open");
        assert!(
            out.contains("Function { huge: true }"),
            "raw message should be preserved in the detail block"
        );
        assert!(out.contains("`src/a.ts`"), "example file should be listed");
        assert!(
            !out.contains("call expression is not lowered yet"),
            "classes without elided detail must be skipped"
        );
    }

    /// Test counts are parsed out of a libtest result line.
    #[test]
    fn parses_test_counts() {
        let line = "test result: FAILED. 1768 passed; 21 failed; 0 ignored";
        assert_eq!(
            test_report::parse_test_counts(line),
            Some(test_report::TestCounts {
                passed: 1768,
                failed: 21
            })
        );
    }

    /// A suite that never reported a summary is an error, not zero failures.
    #[test]
    fn missing_test_summary_is_an_error() {
        let manifest = Path::new("dist/Cargo.toml");
        let error = test_outcome(None, manifest).expect_err("no summary");
        assert!(error.to_string().contains("dist/Cargo.toml"), "{error}");
        let counts = test_report::TestCounts {
            passed: 3,
            failed: 1,
        };
        let outcome = test_outcome(Some(counts), manifest).expect("summary");
        assert_eq!((outcome.passed, outcome.failed), (3, 1));
    }

    /// The first source path is pulled out of a build error string.
    #[test]
    fn extracts_first_abort_file() {
        let message = "\"/work/lib/src/array/at.spec.ts\":\n[ SmeltError ]";
        assert_eq!(
            first_abort_file(message).as_deref(),
            Some("/work/lib/src/array/at.spec.ts")
        );
    }

    /// Serialize a verdict alone, the way `ProbeResult` flattens it.
    fn verdict_json(verdict: &Verdict) -> String {
        serde_json::to_string(verdict).expect("verdict serializes")
    }

    /// The verdict keeps the flat pre-enum JSON spelling consumers read.
    #[test]
    fn verdict_json_keeps_the_flat_shape() {
        assert_eq!(
            verdict_json(&Verdict::Transpiled { tests: None }),
            r#"{"transpiled":true}"#
        );
        assert_eq!(
            verdict_json(&Verdict::Transpiled {
                tests: Some(TestOutcome {
                    passed: 3,
                    failed: 1
                })
            }),
            r#"{"transpiled":true,"tests":{"passed":3,"failed":1}}"#
        );
        assert_eq!(
            verdict_json(&Verdict::Aborted {
                at: AbortSite::File("src/a.ts".to_owned())
            }),
            r#"{"transpiled":false,"abort_file":"src/a.ts"}"#
        );
        assert_eq!(
            verdict_json(&Verdict::Aborted {
                at: AbortSite::FrontendPanic
            }),
            r#"{"transpiled":false,"abort_file":"(frontend panic)"}"#
        );
        assert_eq!(
            verdict_json(&Verdict::Aborted {
                at: AbortSite::Unknown
            }),
            r#"{"transpiled":false}"#
        );
    }

    /// A build error that names no source file is an unknown abort site, and a
    /// caught panic is attributed to the frontend.
    #[test]
    fn verdict_classifies_build_outcomes() {
        let unnamed: CliResult<()> = Err("linker exploded".into());
        assert!(matches!(
            Verdict::of_build(Ok(unnamed)),
            Verdict::Aborted {
                at: AbortSite::Unknown
            }
        ));
        let named: CliResult<()> = Err("src/lib/a.ts:\nboom".into());
        assert!(matches!(
            Verdict::of_build(Ok(named)),
            Verdict::Aborted { at: AbortSite::File(file) } if file == "src/lib/a.ts"
        ));
        // The traceback's first path is the interpreter's, not the program's.
        let guest: CliResult<()> = Err(PythonSpecializationError::Guest {
            status: Some(2_i32),
            stderr: concat!(
                "Traceback (most recent call last):\n",
                "  File \"/usr/lib/python3/importlib/__init__.py\", line 88, in import_module\n",
                "ModuleNotFoundError: No module named 'pytest'\n",
            )
            .to_owned(),
        }
        .into());
        assert!(matches!(
            Verdict::of_build(Ok(guest)),
            Verdict::Aborted { at: AbortSite::Specialization(reason) }
                if reason == "ModuleNotFoundError: No module named 'pytest'"
        ));
        assert!(matches!(
            Verdict::of_build(Err(Box::new("panic"))),
            Verdict::Aborted {
                at: AbortSite::FrontendPanic
            }
        ));
        assert!(matches!(
            Verdict::of_build(Ok(Ok(()))),
            Verdict::Transpiled { tests: None }
        ));
    }
}
