//! The `smelt-unknown-report` section that counts library files and test files
//! apart (see [`crate::file_sections`] for what each is).
//!
//! Two counts are divided. Erasure **records** name their source file in the
//! sidecar. **Occurrences** are tokens of the generated Rust: a module file says
//! which source it lowers in its header, and the sidecar says which kind that
//! source is. The crate root holds the prelude and the types every module
//! shares, so its occurrences belong to no source and are stated as such.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use smelt_hir::ErasureReason;

use crate::{
    erasure::{ErasureSidecar, ReasonRow, class_of, reason_rows},
    file_sections::{FileKind, Groups, Section, SourceFiles},
    report::{bump, push_fmt},
};

/// Avoidable occurrences of one generated file.
pub(crate) struct FileOccurrences<'scan> {
    /// The source its header names, as lowering spelled it; `None` for the
    /// crate root.
    pub(crate) source: Option<&'scan str>,
    /// Its avoidable-erasure occurrences.
    pub(crate) avoidable: usize,
}

/// A report's counts, by kind of source file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct ErasureSections {
    /// Library files then test files, each whole and by `--group`.
    pub(crate) rows: Vec<SectionRow>,
    /// Avoidable occurrences in generated files that lower no one source.
    pub(crate) shared_avoidable_occurrences: usize,
}

/// The counts of one set of source files.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SectionRow {
    /// Which files: `library`, `test`, or one of their groups.
    pub(crate) files: String,
    /// How many source files.
    pub(crate) source_files: usize,
    /// Avoidable occurrences in their generated Rust.
    pub(crate) avoidable_occurrences: usize,
    /// Erasure records in them.
    pub(crate) records: usize,
    /// Records whose reason is avoidable.
    pub(crate) avoidable: usize,
    /// Avoidable records other than `explicit-any`: what a milestone of
    /// `docs/zero-avoidable-erasure.md` needs at zero.
    pub(crate) avoidable_except_explicit_any: usize,
    /// Records per reason, most first.
    pub(crate) by_reason: Vec<ReasonRow>,
}

/// Divide the counts of `sidecars` and of the scanned files.
///
/// `None` when a sidecar does not say which of its files are tests (written
/// before it recorded them), or there is none.
///
/// # Errors
///
/// When `flags` cannot be honoured: there is nothing to divide, or a group is
/// invalid ([`Groups::new`]); and when two sidecars disagree on a file's kind.
pub(crate) fn divide(
    sidecars: &[ErasureSidecar],
    occurrences: &[FileOccurrences<'_>],
    flags: &[(String, String)],
) -> Result<Option<ErasureSections>, String> {
    let Some(files) = merged_files(sidecars)? else {
        if flags.is_empty() {
            return Ok(None);
        }
        return Err(format!(
            "--group needs a `{}` that says which files are tests; rebuild the crate with this \
             smelt",
            crate::erasure::SIDECAR_FILE_NAME
        ));
    };
    let groups = Groups::new(flags, files.keys().map(String::as_str))?;
    let located = occurrences
        .iter()
        .map(|file| {
            let recorded = file.source.and_then(|source| recorded_file(source, &files));
            (recorded, file.avoidable)
        })
        .collect::<Vec<_>>();
    let rows = groups
        .sections()
        .iter()
        .map(|section| section_row(section, sidecars, &files, &located))
        .collect();
    let shared_avoidable_occurrences = located
        .iter()
        .filter(|(recorded, _)| recorded.is_none())
        .map(|(_, avoidable)| avoidable)
        .sum();
    Ok(Some(ErasureSections {
        rows,
        shared_avoidable_occurrences,
    }))
}

/// Every sidecar's files in one map; `None` when one does not record them.
fn merged_files(sidecars: &[ErasureSidecar]) -> Result<Option<SourceFiles>, String> {
    if sidecars.is_empty() {
        return Ok(None);
    }
    let mut merged = SourceFiles::new();
    for sidecar in sidecars {
        let Some(files) = &sidecar.files else {
            return Ok(None);
        };
        for (file, kind) in files {
            if merged
                .insert(file.clone(), *kind)
                .is_some_and(|prior| prior != *kind)
            {
                return Err(format!(
                    "`{file}` is a test file in one sidecar and a library file in another; report \
                     on each crate separately"
                ));
            }
        }
    }
    Ok(Some(merged))
}

/// The sidecar's name of the source a generated file's header spells.
///
/// The header keeps the path as lowering resolved it (`<manifest dir>/src/a.ts`)
/// and the sidecar's is relative to the manifest, so the longest recorded tail
/// of the header path is the file.
fn recorded_file<'files>(
    header: &str,
    files: &'files SourceFiles,
) -> Option<(&'files str, FileKind)> {
    let mut tail = header;
    loop {
        if let Some((file, kind)) = files.get_key_value(tail) {
            return Some((file.as_str(), *kind));
        }
        tail = tail.split_once('/')?.1;
    }
}

/// Count one section's files, occurrences and records.
fn section_row(
    section: &Section<'_>,
    sidecars: &[ErasureSidecar],
    files: &SourceFiles,
    located: &[(Option<(&str, FileKind)>, usize)],
) -> SectionRow {
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let mut row = SectionRow {
        files: section.label(),
        source_files: files
            .iter()
            .filter(|(file, kind)| section.covers(file, **kind))
            .count(),
        avoidable_occurrences: located
            .iter()
            .filter(|(recorded, _)| recorded.is_some_and(|(file, kind)| section.covers(file, kind)))
            .map(|(_, avoidable)| avoidable)
            .sum(),
        records: 0,
        avoidable: 0,
        avoidable_except_explicit_any: 0,
        by_reason: Vec::new(),
    };
    for record in sidecars.iter().flat_map(|sidecar| &sidecar.records) {
        // A record whose span names no source of the crate is a library
        // record: a count that must reach zero never drops one.
        let kind = files
            .get(&record.file)
            .copied()
            .unwrap_or(FileKind::Library);
        if !section.covers(&record.file, kind) {
            continue;
        }
        row.records = row.records.saturating_add(1);
        bump(&mut reasons, record.reason.clone(), 1);
        if class_of(&record.reason) == "avoidable" {
            row.avoidable = row.avoidable.saturating_add(1);
            if record.reason != ErasureReason::ExplicitAny.name() {
                row.avoidable_except_explicit_any =
                    row.avoidable_except_explicit_any.saturating_add(1);
            }
        }
    }
    row.by_reason = reason_rows(reasons);
    row
}

/// Render the sections as Markdown; `by_reason` orders the reasons.
pub(crate) fn render_markdown(
    out: &mut String,
    sections: &ErasureSections,
    by_reason: &[ReasonRow],
) {
    push_fmt(out, format_args!("## Library and test files\n\n"));
    push_fmt(
        out,
        format_args!(
            "Test files are the ones the manifest's `test-globs` select. A milestone of \
             `docs/zero-avoidable-erasure.md` needs the last column at zero.\n\n"
        ),
    );
    push_fmt(
        out,
        format_args!(
            "| Files | Source files | Avoidable occurrences | Records | Avoidable records | \
             Avoidable records except `explicit-any` |\n| --- | ---: | ---: | ---: | ---: | ---: |\n"
        ),
    );
    for row in &sections.rows {
        push_fmt(
            out,
            format_args!(
                "| {} | {} | {} | {} | {} | {} |\n",
                row.files,
                row.source_files,
                row.avoidable_occurrences,
                row.records,
                row.avoidable,
                row.avoidable_except_explicit_any
            ),
        );
    }
    push_fmt(
        out,
        format_args!(
            "\nThe crate root, which lowers no one source file, holds {} more avoidable \
             occurrence(s).\n\n",
            sections.shared_avoidable_occurrences
        ),
    );
    push_fmt(
        out,
        format_args!("Records by reason:\n\n| Reason | Class |"),
    );
    for row in &sections.rows {
        push_fmt(out, format_args!(" {} |", row.files));
    }
    push_fmt(out, format_args!("\n| --- | --- |"));
    for _ in &sections.rows {
        push_fmt(out, format_args!(" ---: |"));
    }
    out.push('\n');
    for reason in by_reason {
        push_fmt(
            out,
            format_args!("| `{}` | {} |", reason.reason, reason.class),
        );
        for row in &sections.rows {
            let count = row
                .by_reason
                .iter()
                .find(|entry| entry.reason == reason.reason)
                .map_or(0, |entry| entry.count);
            push_fmt(out, format_args!(" {count} |"));
        }
        out.push('\n');
    }
    out.push('\n');
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails fast on what it set up")]
mod tests {
    use super::*;

    /// The sidecar of a crate with one library and one test file. date-fns
    /// names its specs `test.ts`, so no `*.test.*` rule tells them apart.
    fn sidecar() -> ErasureSidecar {
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "files": { "src/add/index.ts": "library", "src/add/test.ts": "test" },
            "totals": {},
            "records": [
                { "file": "src/add/index.ts", "line": 1, "column": 1, "reason": "explicit-any",
                  "class": "avoidable", "origin": "frontend", "severity": "allow" },
                { "file": "src/add/index.ts", "line": 2, "column": 1, "reason": "type-level",
                  "class": "avoidable", "origin": "frontend", "severity": "allow" },
                { "file": "src/add/index.ts", "line": 3, "column": 1, "reason": "source-unknown",
                  "class": "legitimate", "origin": "frontend", "severity": "allow" },
                { "file": "src/add/test.ts", "line": 1, "column": 1, "reason": "type-level",
                  "class": "avoidable", "origin": "frontend", "severity": "allow" },
                { "file": "src/add/test.ts", "line": 2, "column": 1, "reason": "by-name",
                  "class": "avoidable", "origin": "frontend", "severity": "allow" },
            ],
        }))
        .expect("a sidecar")
    }

    /// One scan: 5 occurrences in the library module, 7 in the test module and
    /// 11 in the crate root.
    fn occurrences() -> Vec<FileOccurrences<'static>> {
        [
            (Some("repos/date-fns/src/add/index.ts"), 5),
            (Some("repos/date-fns/src/add/test.ts"), 7),
            (None, 11),
        ]
        .map(|(source, avoidable)| FileOccurrences { source, avoidable })
        .into()
    }

    /// `(files, occurrences, records, avoidable, avoidable except explicit-any)`.
    fn counts(sections: &ErasureSections) -> Vec<(&str, usize, usize, usize, usize)> {
        sections
            .rows
            .iter()
            .map(|row| {
                (
                    row.files.as_str(),
                    row.avoidable_occurrences,
                    row.records,
                    row.avoidable,
                    row.avoidable_except_explicit_any,
                )
            })
            .collect()
    }

    /// Every count lands on its own kind of file, `explicit-any` leaves only
    /// the milestone count, and the crate root is stated apart.
    #[test]
    fn library_and_test_files_are_counted_apart() {
        let sections = divide(&[sidecar()], &occurrences(), &[])
            .expect("divides")
            .expect("the sidecar records its files");
        assert_eq!(
            counts(&sections),
            [("library", 5, 3, 2, 1), ("test", 7, 2, 2, 2)]
        );
        assert_eq!(sections.shared_avoidable_occurrences, 11);
        let test_reasons = &sections.rows.last().expect("test row").by_reason;
        assert!(test_reasons.iter().all(|row| row.reason != "explicit-any"));
    }

    /// Records and occurrences follow the recorded kind: with the test file
    /// recorded as a library file, the counts above do not hold.
    #[test]
    fn a_misclassified_file_moves_the_counts() {
        let mut wrong = sidecar();
        wrong
            .files
            .as_mut()
            .expect("files")
            .insert("src/add/test.ts".to_owned(), FileKind::Library);
        let sections = divide(&[wrong], &occurrences(), &[])
            .expect("divides")
            .expect("files");
        assert_eq!(
            counts(&sections),
            [("library", 12, 5, 4, 3), ("test", 0, 0, 0, 0)]
        );
    }

    /// A sidecar that does not record its files is reported without sections,
    /// and refused when a group asks for them.
    #[test]
    fn a_sidecar_without_files_has_no_sections() {
        let mut old = sidecar();
        old.files = None;
        assert!(
            divide(std::slice::from_ref(&old), &[], &[])
                .expect("no flags")
                .is_none()
        );
        let flags = [("add".to_owned(), "src/add/**".to_owned())];
        let error = divide(&[old], &[], &flags).expect_err("cannot group");
        assert!(error.contains("which files are tests"), "{error}");
    }
}
