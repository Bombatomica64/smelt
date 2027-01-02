//! What a build and `smelt check` say of the marks `@parallel` that have no effect.
//!
//! The program is as right either way, so each is a warning at the mark, with the loop and
//! the place that keeps it on one core (`docs/design/multi-core.md`).

use std::io::Write as _;
use std::path::Path;

use smelt_codegen_rust::{CrateKind, RefusedSplit, SettledProgram};
use smelt_stdlib::DiagnosticCategory;

use crate::erasure::SourceIndex;
use crate::lowering::{self, LoweredSources, ManifestDiagnostic, Severity};

/// The name of the warning, and its category in the JSON of `smelt check`.
const CODE: &str = "parallel";

/// One warning for each of `refused`.
pub(crate) fn warnings(
    krate: &smelt_hir::Crate,
    sources: &LoweredSources,
    refused: &[RefusedSplit],
    manifest_dir: &Path,
) -> Vec<ManifestDiagnostic> {
    let index = SourceIndex::new(krate, sources, manifest_dir);
    refused
        .iter()
        .map(|one| {
            let (file, line, column) = index.place(one.mark);
            // A place in the file of the mark needs no path.
            let place_of = |span| {
                let (other, line, column) = index.place(span);
                let path = (other != file).then(|| format!("{}:", other.display()));
                format!("{}{line}:{column}", path.unwrap_or_default())
            };
            let message = one.stays.as_ref().map_or_else(
                || "there is no loop below this mark".to_owned(),
                |stays| {
                    let inside = stays.callee.as_ref();
                    let inside = inside.map(|name| format!("it calls `{name}`, and there "));
                    let place = stays.place.map(|span| format!(" ({})", place_of(span)));
                    format!(
                        "the loop at {} stays on one core: {}{}{}",
                        place_of(stays.at),
                        inside.unwrap_or_default(),
                        stays.why.text(),
                        place.unwrap_or_default()
                    )
                },
            );
            ManifestDiagnostic {
                file: file.display().to_string(),
                category: DiagnosticCategory::Parallel,
                code: CODE,
                message,
                line: Some(line),
                column: Some(column),
                severity: Some(Severity::Warning),
            }
        })
        .collect()
}

/// The warnings of a program that is not built. Which records have a handle is decided with
/// the whole program, so one with a mark is lowered as far as that, and no other is. Where
/// that fails, a build says why.
pub(crate) fn unbuilt_warnings(
    krate: &smelt_hir::Crate,
    sources: &LoweredSources,
    manifest_dir: &Path,
) -> Vec<ManifestDiagnostic> {
    if krate.parallel_marks.is_empty() {
        return Vec::new();
    }
    let Ok(made) = lowering::lower_to_emittable_mir(krate, None) else {
        return Vec::new();
    };
    let refused = SettledProgram::of_planned(&made.mir).and_then(|settled| {
        let prepared = settled.prepare_for(CrateKind::Program)?;
        Ok(prepared.refused_splits().to_vec())
    });
    warnings(krate, sources, &refused.unwrap_or_default(), manifest_dir)
}

/// Prints `found` to stderr.
pub(crate) fn print(found: &[ManifestDiagnostic]) {
    let mut stderr = std::io::stderr().lock();
    for one in found {
        let place = match (one.line, one.column) {
            (Some(line), Some(column)) => format!(":{line}:{column}"),
            _ => String::new(),
        };
        let _ignored = writeln!(
            stderr,
            "warning[{CODE}]: {}{place}: {}",
            one.file, one.message
        );
    }
}
