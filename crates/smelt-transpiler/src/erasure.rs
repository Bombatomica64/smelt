//! Erasure reasons surfaced to users: severities, diagnostics and the
//! `smelt-erasure.json` sidecar.
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631),
//! `src/sema/aot_rules.rs` (rules with `allow`/`warn`/`deny` severities, per
//! rule defaults, per-path scoped settings) and
//! `docs/bundler/aot-adoption.mdx` (how the rules surface to users).
//!
//! The frontends record every decision to erase a value to the tagged runtime
//! value in `smelt_hir::Crate::erasures`, and the Rust backend returns the
//! erasures it decides itself (`smelt_codegen_rust::emit_crate_with_modules_reporting`).
//! This module resolves each record to `file:line:col`, decides its severity
//! from the manifest's `[erasure]` table and the `--erasure` CLI flags, prints
//! `warning[erasure/<reason>]` / `error[erasure/<reason>]` diagnostics, and
//! writes the deterministic sidecar the `smelt-unknown-report` command reads.
//!
//! # Configuration
//!
//! ```toml
//! [erasure]
//! default = "allow"            # every reason (optional)
//! explicit-any = "warn"        # one reason
//!
//! [[erasure.scope]]
//! paths = ["src/core/**"]      # manifest-relative globs
//! missing-annotation = "deny"
//! ```
//!
//! On the CLI, `--erasure <reason>=<level>` (repeatable) sets a reason for
//! every file, `--erasure <reason>:<glob>=<level>` for matching files, and
//! `all` stands for every reason. Settings apply in order — reason defaults,
//! then the manifest's `default`, its per-reason levels, its scopes in order,
//! then the CLI flags in order — and the last matching setting wins, as in
//! Bun.

use std::{
    collections::{BTreeMap, HashMap},
    io::Write as _,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use smelt_frontend_ts::project_relative;
use smelt_hir::{ErasureReason, ErasureRecord, ErasureSeverity};

use crate::config::{ErasureLayer, ErasureLevel};
use crate::erasure_sections::ErasureSections;
use crate::file_sections::{SourceFiles, display_relative};
use crate::lowering::LoweredSources;
use crate::report::{Schema, SchemaVersion, push_fmt};
use crate::source_files::path_matches_glob;

/// File name of the sidecar written next to the generated crate's `src/`.
pub(crate) const SIDECAR_FILE_NAME: &str = "smelt-erasure.json";

impl From<ErasureLevel> for ErasureSeverity {
    /// Map the manifest spelling onto the shared severity.
    fn from(level: ErasureLevel) -> Self {
        match level {
            ErasureLevel::Allow => Self::Allow,
            ErasureLevel::Warn => Self::Warn,
            ErasureLevel::Deny => Self::Deny,
        }
    }
}

/// One ordered setting: which reason (all when `None`), which files (all when
/// `None`), and the severity.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Setting {
    /// The reason set, or every reason.
    reason: Option<ErasureReason>,
    /// Manifest-relative globs the setting is limited to.
    scope: Option<Vec<String>>,
    /// The severity it sets.
    severity: ErasureSeverity,
}

/// Resolved erasure settings for one command run.
#[derive(Clone, Debug, Default)]
pub(crate) struct ErasureSettings {
    /// Ordered settings; the last matching one wins.
    settings: Vec<Setting>,
}

/// Name standing for every reason in `--erasure all=<level>` (Bun's `all`).
const EVERY_REASON: &str = "all";

/// Parse a reason name, accepting [`EVERY_REASON`].
fn parse_reason(name: &str) -> Result<Option<ErasureReason>, String> {
    if name == EVERY_REASON {
        return Ok(None);
    }
    ErasureReason::named(name).map(Some).ok_or_else(|| {
        let known = ErasureReason::all()
            .map(ErasureReason::name)
            .collect::<Vec<_>>()
            .join(", ");
        format!("unknown erasure reason `{name}`; known reasons: {EVERY_REASON}, {known}")
    })
}

impl ErasureSettings {
    /// Build settings from the manifest's `[erasure]` layers, in application
    /// order (`crate::config::Config::erasure_layers`), and the CLI
    /// `--erasure` flags.
    pub(crate) fn new<'table>(
        manifest: impl IntoIterator<Item = ErasureLayer<'table>>,
        cli: &[String],
    ) -> Result<Self, String> {
        let mut settings = Vec::new();
        for (scope, default, levels) in manifest {
            push_levels(&mut settings, default, levels, scope)?;
        }
        for flag in cli {
            settings.push(parse_cli_setting(flag)?);
        }
        Ok(Self { settings })
    }

    /// The severity of `reason` in the manifest-relative file `relative`.
    pub(crate) fn severity(&self, reason: ErasureReason, relative: &Path) -> ErasureSeverity {
        self.settings
            .iter()
            .rev()
            .filter(|setting| setting.reason.is_none_or(|set| set == reason))
            .find(|setting| {
                setting
                    .scope
                    .as_ref()
                    .is_none_or(|globs| globs.iter().any(|glob| path_matches_glob(relative, glob)))
            })
            .map_or_else(|| reason.default_severity(), |setting| setting.severity)
    }
}

/// Append the settings of one table (`default` first, then each reason).
fn push_levels(
    settings: &mut Vec<Setting>,
    default: Option<ErasureLevel>,
    levels: &BTreeMap<String, ErasureLevel>,
    scope: Option<&[String]>,
) -> Result<(), String> {
    let scope = scope.map(<[String]>::to_vec);
    if let Some(level) = default {
        settings.push(Setting {
            reason: None,
            scope: scope.clone(),
            severity: level.into(),
        });
    }
    for (name, level) in levels {
        let reason = parse_reason(name).map_err(|error| format!("[erasure]: {error}"))?;
        settings.push(Setting {
            reason,
            scope: scope.clone(),
            severity: (*level).into(),
        });
    }
    Ok(())
}

/// Parse one `--erasure <reason>[:<glob>]=<level>` flag.
fn parse_cli_setting(flag: &str) -> Result<Setting, String> {
    let (target, level) = flag
        .rsplit_once('=')
        .ok_or_else(|| format!("--erasure `{flag}`: expected `<reason>[:<glob>]=<level>`"))?;
    let severity = ErasureSeverity::named(level).ok_or_else(|| {
        format!("--erasure `{flag}`: unknown level `{level}`; use allow, warn or deny")
    })?;
    let (name, scope) = match target.split_once(':') {
        Some((name, glob)) if !glob.is_empty() => (name, Some(vec![glob.to_owned()])),
        Some((name, _)) => (name, None),
        None => (target, None),
    };
    let reason = parse_reason(name).map_err(|error| format!("--erasure `{flag}`: {error}"))?;
    Ok(Setting {
        reason,
        scope,
        severity,
    })
}

/// Where a record was decided.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ErasureOrigin {
    /// A frontend lowering site (`Crate::erasures`).
    Frontend,
    /// The Rust backend's type rendering.
    Backend,
}

/// One record resolved to a source location, as written to the sidecar.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ResolvedErasure {
    /// Manifest-relative source file (`/` separators).
    pub(crate) file: String,
    /// 1-based line.
    pub(crate) line: u32,
    /// 1-based column (UTF-8 bytes).
    pub(crate) column: u32,
    /// Reason name.
    pub(crate) reason: String,
    /// `legitimate` or `avoidable`.
    pub(crate) class: String,
    /// Frontend or backend.
    pub(crate) origin: ErasureOrigin,
    /// Short detail, may be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) detail: String,
    /// Effective severity (`allow`, `warn`, `deny`).
    pub(crate) severity: String,
}

impl ResolvedErasure {
    /// Sort key: file, line, column, reason, detail, origin.
    fn key(&self) -> (&str, u32, u32, &str, &str, ErasureOrigin) {
        (
            self.file.as_str(),
            self.line,
            self.column,
            self.reason.as_str(),
            self.detail.as_str(),
            self.origin,
        )
    }
}

/// The `smelt-erasure.json` sidecar.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct ErasureSidecar {
    /// Format version; reading another is an error.
    pub(crate) version: SchemaVersion<Self>,
    /// Every source of the crate and whether it is a library or a test file.
    /// Absent from a sidecar written before builds recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) files: Option<SourceFiles>,
    /// Record counts per reason name.
    pub(crate) totals: BTreeMap<String, usize>,
    /// Every record, sorted by file, line, column, reason.
    pub(crate) records: Vec<ResolvedErasure>,
}

impl Schema for ErasureSidecar {
    const NAME: &'static str = "erasure sidecar";
    const VERSION: u32 = 1;
}

/// Source text and display path per file id.
pub(crate) struct SourceIndex<'run> {
    /// File id -> (manifest-relative display path, the text it was lowered from).
    files: HashMap<smelt_hir::FileId, (PathBuf, Option<&'run str>)>,
}

impl<'run> SourceIndex<'run> {
    /// Index the crate's modules: their file ids, paths and the text each was
    /// lowered from. Spans index that text, so it is never re-read from disk:
    /// a typed version's file exists only in memory, and a file may have
    /// changed since it was lowered.
    pub(crate) fn new(
        krate: &smelt_hir::Crate,
        sources: &'run LoweredSources,
        manifest_dir: &Path,
    ) -> Self {
        let files = krate
            .modules
            .iter()
            .map(|module| {
                let relative = project_relative(manifest_dir, Path::new(&module.source.path));
                (
                    module.source.file,
                    (PathBuf::from(relative), sources.text(module.source.file)),
                )
            })
            .collect();
        Self { files }
    }

    /// The file, line and column where `span` begins.
    pub(crate) fn place(&self, span: smelt_hir::Span) -> (PathBuf, u32, u32) {
        let unknown = || (PathBuf::from("<unknown>"), None);
        let (file, text) = self
            .files
            .get(&span.file)
            .map_or_else(unknown, |(path, text)| (path.clone(), *text));
        let (line, column) = text
            .and_then(|text| smelt_hir::line_col(text, span.start))
            .unwrap_or((1, 1));
        (file, line, column)
    }
}

/// `file:line:column` of `span`.
pub(crate) fn place_text(
    krate: &smelt_hir::Crate,
    sources: &LoweredSources,
    manifest_dir: &Path,
    span: smelt_hir::Span,
) -> String {
    let index = SourceIndex::new(krate, sources, manifest_dir);
    let (file, line, column) = index.place(span);
    format!("{}:{line}:{column}", display_relative(&file))
}

/// Resolve, classify and sort every record of a run.
pub(crate) fn resolve(
    krate: &smelt_hir::Crate,
    sources: &LoweredSources,
    backend: &[ErasureRecord],
    manifest_dir: &Path,
    settings: &ErasureSettings,
) -> Vec<ResolvedErasure> {
    let index = SourceIndex::new(krate, sources, manifest_dir);
    let mut frontend = krate.erasures.clone();
    smelt_hir::normalize_erasures(&mut frontend);
    let mut backend = backend.to_vec();
    smelt_hir::normalize_erasures(&mut backend);
    let mut resolved = frontend
        .iter()
        .map(|record| (record, ErasureOrigin::Frontend))
        .chain(
            backend
                .iter()
                .map(|record| (record, ErasureOrigin::Backend)),
        )
        .map(|(record, origin)| {
            let (relative, line, column) = index.place(record.span);
            ResolvedErasure {
                file: display_relative(&relative),
                line,
                column,
                reason: record.reason.name().to_owned(),
                class: record.reason.class().as_str().to_owned(),
                origin,
                detail: record.detail.clone(),
                severity: settings
                    .severity(record.reason, &relative)
                    .as_str()
                    .to_owned(),
            }
        })
        .collect::<Vec<_>>();
    resolved.sort_by(|left, right| left.key().cmp(&right.key()));
    resolved.dedup_by(|left, right| left.key() == right.key());
    resolved
}

/// The one-line message of a record.
pub(crate) fn message(record: &ResolvedErasure) -> String {
    let help = ErasureReason::named(&record.reason).map_or("", |reason| reason.info().help);
    if record.detail.is_empty() {
        help.to_owned()
    } else {
        format!("{help} ({})", record.detail)
    }
}

/// Print `warn`/`deny` records to stderr and return how many were denied.
///
/// Format: `warning[erasure/<reason>]: <file>:<line>:<col>: <message>`.
pub(crate) fn print_diagnostics(records: &[ResolvedErasure]) -> usize {
    let mut stderr = std::io::stderr().lock();
    let mut denied = 0usize;
    for record in records {
        let label = match record.severity.as_str() {
            "warn" => "warning",
            "deny" => {
                denied = denied.saturating_add(1);
                "error"
            }
            _ => continue,
        };
        let _ignored = writeln!(
            stderr,
            "{label}[erasure/{}]: {}:{}:{}: {}",
            record.reason,
            record.file,
            record.line,
            record.column,
            message(record)
        );
    }
    denied
}

/// The error a run fails with when `denied` records were denied.
pub(crate) fn denied_error(denied: usize) -> Box<dyn std::error::Error> {
    format!(
        "{denied} erasure(s) denied by the `[erasure]` settings; see the `error[erasure/...]` \
         lines above"
    )
    .into()
}

/// Build the deterministic sidecar from resolved records and the crate's files.
pub(crate) fn sidecar(records: &[ResolvedErasure], files: SourceFiles) -> ErasureSidecar {
    let mut totals = BTreeMap::new();
    for record in records {
        let count: &mut usize = totals.entry(record.reason.clone()).or_default();
        *count = count.saturating_add(1);
    }
    ErasureSidecar {
        version: SchemaVersion::CURRENT,
        files: Some(files),
        totals,
        records: records.to_vec(),
    }
}

/// Write the sidecar into `output_dir`, only when its bytes change (keeps the
/// generated crate's mtimes stable, like the Rust emitter).
pub(crate) fn write_sidecar(
    output_dir: &Path,
    records: &[ResolvedErasure],
    files: SourceFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut text = serde_json::to_string_pretty(&sidecar(records, files))?;
    text.push('\n');
    let path = output_dir.join(SIDECAR_FILE_NAME);
    if std::fs::read_to_string(&path).is_ok_and(|existing| existing == text) {
        return Ok(());
    }
    std::fs::write(path, text)?;
    Ok(())
}

/// Load a sidecar from `path`.
pub(crate) fn load_sidecar(path: &Path) -> Result<ErasureSidecar, String> {
    crate::report::load_json(path, "")
}

/// Avoidable source lines listed in a report, most erased first.
const REPORT_LINE_LIMIT: usize = 200;

/// The per-reason / per-source-line breakdown the `smelt-unknown-report`
/// command adds when a sidecar is available.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct ErasureBreakdown {
    /// Records read from the sidecars.
    pub(crate) records: usize,
    /// Records whose reason is avoidable.
    pub(crate) avoidable: usize,
    /// One row per reason, most records first.
    pub(crate) by_reason: Vec<ReasonRow>,
    /// Distinct avoidable `(file, line, reason)` groups.
    pub(crate) avoidable_lines_total: usize,
    /// The avoidable groups with the most records, capped at
    /// [`REPORT_LINE_LIMIT`]; the sidecar keeps every record.
    pub(crate) avoidable_lines: Vec<LineRow>,
    /// The counts of library files and of test files, when every sidecar says
    /// which is which. Optional so older baselines keep parsing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sections: Option<ErasureSections>,
}

/// Records of one reason.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ReasonRow {
    /// Reason name.
    pub(crate) reason: String,
    /// `legitimate` or `avoidable`.
    pub(crate) class: String,
    /// Records with this reason.
    pub(crate) count: usize,
}

/// Avoidable records of one reason on one source line.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct LineRow {
    /// Manifest-relative source file.
    pub(crate) file: String,
    /// 1-based line.
    pub(crate) line: u32,
    /// Reason name.
    pub(crate) reason: String,
    /// Records on this line with this reason.
    pub(crate) count: usize,
    /// The first record's detail, may be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) detail: String,
}

/// Aggregate sidecar records into the report breakdown.
///
/// The class comes from the reason table, not from the sidecar's own `class`
/// field, so a stale sidecar cannot reclassify a reason.
pub(crate) fn breakdown(sidecars: &[ErasureSidecar]) -> ErasureBreakdown {
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let mut lines: BTreeMap<(String, u32, String), (usize, String)> = BTreeMap::new();
    let mut records = 0usize;
    let mut avoidable = 0usize;
    for record in sidecars.iter().flat_map(|sidecar| &sidecar.records) {
        records = records.saturating_add(1);
        let count: &mut usize = reasons.entry(record.reason.clone()).or_default();
        *count = count.saturating_add(1);
        if class_of(&record.reason) != "avoidable" {
            continue;
        }
        avoidable = avoidable.saturating_add(1);
        let entry = lines
            .entry((record.file.clone(), record.line, record.reason.clone()))
            .or_insert_with(|| (0, record.detail.clone()));
        entry.0 = entry.0.saturating_add(1);
    }
    let avoidable_lines_total = lines.len();
    let mut avoidable_lines = lines
        .into_iter()
        .map(|((file, line, reason), (count, detail))| LineRow {
            file,
            line,
            reason,
            count,
            detail,
        })
        .collect::<Vec<_>>();
    avoidable_lines.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then(left.file.cmp(&right.file))
            .then(left.line.cmp(&right.line))
            .then(left.reason.cmp(&right.reason))
    });
    avoidable_lines.truncate(REPORT_LINE_LIMIT);
    ErasureBreakdown {
        records,
        avoidable,
        by_reason: reason_rows(reasons),
        avoidable_lines_total,
        avoidable_lines,
        sections: None,
    }
}

/// One row per reason, most records first.
pub(crate) fn reason_rows(reasons: BTreeMap<String, usize>) -> Vec<ReasonRow> {
    let mut rows = reasons
        .into_iter()
        .map(|(reason, count)| ReasonRow {
            class: class_of(&reason).to_owned(),
            reason,
            count,
        })
        .collect::<Vec<_>>();
    rows.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then(left.reason.cmp(&right.reason))
    });
    rows
}

/// The class of a reason name: `legitimate`, `avoidable`, or `avoidable` for a
/// name this build does not know (conservative: never hide erasure).
pub(crate) fn class_of(reason: &str) -> &'static str {
    ErasureReason::named(reason).map_or("avoidable", |reason| reason.class().as_str())
}

/// Render the breakdown as the report's Markdown section.
pub(crate) fn render_breakdown_markdown(out: &mut String, breakdown: &ErasureBreakdown) {
    match &breakdown.sections {
        Some(sections) => {
            crate::erasure_sections::render_markdown(out, sections, &breakdown.by_reason);
        }
        None => push_fmt(
            out,
            format_args!(
                "The `{SIDECAR_FILE_NAME}` sidecar does not say which files are tests, so library \
                 and test files are not counted apart; rebuild the crate with this smelt.\n\n"
            ),
        ),
    }
    push_fmt(
        out,
        format_args!("## Avoidable erasure by reason and source line\n"),
    );
    out.push('\n');
    push_fmt(
        out,
        format_args!(
            "From the `{SIDECAR_FILE_NAME}` sidecar: {} erasure decision(s) recorded where lowering \
            chose the tagged runtime value, {} of them avoidable.\n",
            breakdown.records, breakdown.avoidable
        ),
    );
    out.push('\n');
    push_fmt(out, format_args!("| Reason | Class | Decisions |\n"));
    push_fmt(out, format_args!("| --- | --- | ---: |\n"));
    for row in &breakdown.by_reason {
        push_fmt(
            out,
            format_args!("| `{}` | {} | {} |\n", row.reason, row.class, row.count),
        );
    }
    out.push('\n');
    if breakdown.avoidable_lines.is_empty() {
        return;
    }
    push_fmt(
        out,
        format_args!(
            "Avoidable source lines (top {} of {}):\n",
            breakdown.avoidable_lines.len(),
            breakdown.avoidable_lines_total
        ),
    );
    out.push('\n');
    push_fmt(
        out,
        format_args!("| Source line | Reason | Decisions | Detail |\n"),
    );
    push_fmt(out, format_args!("| --- | --- | ---: | --- |\n"));
    for row in &breakdown.avoidable_lines {
        push_fmt(
            out,
            format_args!(
                "| `{}:{}` | `{}` | {} | {} |\n",
                row.file,
                row.line,
                row.reason,
                row.count,
                row.detail.replace('|', "\\|")
            ),
        );
    }
    out.push('\n');
}

/// A short human summary of records per reason, for messages.
#[cfg(test)]
fn summary(records: &[ResolvedErasure]) -> String {
    let mut out = String::new();
    for (reason, count) in sidecar(records, SourceFiles::new()).totals {
        push_fmt(&mut out, format_args!("{reason}: {count}\n"));
    }
    out
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails fast on what it set up")]
mod tests {
    use super::*;
    use crate::config::ErasureConfig;

    /// Parse a manifest `[erasure]` table from TOML text.
    fn config(text: &str) -> ErasureConfig {
        toml::from_str(text).expect("erasure table parses")
    }

    /// A record's line comes from the text the module was lowered from, never
    /// from the file on disk: here the file does not exist at all (a typed
    /// version laid in memory), and the span is on line 3 of the lowered text.
    #[test]
    fn spans_resolve_against_the_lowered_text() {
        let mut krate = smelt_hir::Crate::new();
        let file = smelt_hir::FileId(0);
        krate.push_module(smelt_hir::Module::new(
            "main",
            smelt_hir::SourceFile {
                path: "does/not/exist/main.ts".to_owned(),
                language: smelt_hir::Language::TypeScript,
                file,
            },
        ));
        let text = "const a = 1;\nconst b = 2;\nconst c: any = 3;\n";
        let start = u32::try_from(text.find("any").expect("in the text")).expect("small offset");
        krate.erasures.push(ErasureRecord::new(
            ErasureReason::ExplicitAny,
            smelt_hir::Span::new(file, start, start + 3),
            "",
        ));
        let sources = LoweredSources::from_texts([(file, text.to_owned())]);
        let settings = ErasureSettings::new([], &[]).expect("settings");
        let resolved = resolve(&krate, &sources, &[], Path::new("."), &settings);
        let lines = resolved
            .iter()
            .map(|record| (record.line, record.column))
            .collect::<Vec<_>>();
        assert_eq!(lines, [(3, 10)]);
    }

    /// Defaults: every reason allows except `unclassified`, which warns.
    #[test]
    fn defaults_follow_the_reason_table() {
        let settings = ErasureSettings::new([], &[]).expect("settings");
        let file = Path::new("src/a.ts");
        assert_eq!(
            settings.severity(ErasureReason::ExplicitAny, file),
            ErasureSeverity::Allow
        );
        assert_eq!(
            settings.severity(ErasureReason::Unclassified, file),
            ErasureSeverity::Warn
        );
    }

    /// The manifest's default, per-reason levels and scopes apply in order,
    /// and CLI flags override them.
    #[test]
    fn manifest_scopes_and_cli_flags_apply_in_order() {
        let table = config(
            r#"
            default = "warn"
            explicit-any = "deny"
            [[scope]]
            paths = ["vendor/**"]
            default = "allow"
            "#,
        );
        let settings = ErasureSettings::new(table.layers(), &[]).expect("settings");
        let src = Path::new("src/a.ts");
        let vendor = Path::new("vendor/lib/b.ts");
        assert_eq!(
            settings.severity(ErasureReason::ExplicitAny, src),
            ErasureSeverity::Deny
        );
        assert_eq!(
            settings.severity(ErasureReason::TypeLevel, src),
            ErasureSeverity::Warn
        );
        assert_eq!(
            settings.severity(ErasureReason::ExplicitAny, vendor),
            ErasureSeverity::Allow
        );

        let cli = vec![
            "explicit-any=allow".to_owned(),
            "all:vendor/**=deny".to_owned(),
        ];
        let settings = ErasureSettings::new(table.layers(), &cli).expect("settings");
        assert_eq!(
            settings.severity(ErasureReason::ExplicitAny, src),
            ErasureSeverity::Allow
        );
        assert_eq!(
            settings.severity(ErasureReason::TypeLevel, vendor),
            ErasureSeverity::Deny
        );
    }

    /// Unknown reasons and levels are rejected with the list of known names.
    #[test]
    fn unknown_names_are_rejected() {
        let error = ErasureSettings::new([], &["no-such=warn".to_owned()]).unwrap_err();
        assert!(
            error.contains("unknown erasure reason `no-such`"),
            "{error}"
        );
        assert!(error.contains("explicit-any"), "{error}");
        let error = ErasureSettings::new([], &["explicit-any=loud".to_owned()]).unwrap_err();
        assert!(error.contains("unknown level `loud`"), "{error}");
        let table = config("typo-reason = \"warn\"");
        assert!(ErasureSettings::new(table.layers(), &[]).is_err());
    }

    /// The sidecar totals count records per reason.
    #[test]
    fn sidecar_totals_count_records() {
        let record = |reason: &str, line| ResolvedErasure {
            file: "a.ts".to_owned(),
            line,
            column: 1,
            reason: reason.to_owned(),
            class: "avoidable".to_owned(),
            origin: ErasureOrigin::Frontend,
            detail: String::new(),
            severity: "allow".to_owned(),
        };
        let records = vec![
            record("explicit-any", 1),
            record("explicit-any", 2),
            record("type-level", 3),
        ];
        assert_eq!(summary(&records), "explicit-any: 2\ntype-level: 1\n");
    }
}
