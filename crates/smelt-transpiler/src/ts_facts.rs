//! TypeScript 7 checker facts for a manifest's TypeScript sources.
//!
//! Before the frontend lowers a crate, the transpiler type-checks every
//! TypeScript source of the dependency closure as one program with the
//! embedded TypeScript 7 checker (`smelt-ts-types`) and hands the resulting
//! span-keyed facts to each module's lowering through `FrontendOptions::ts_facts`. Each source is analysed
//! under exactly the path string it is lowered under, so the frontend looks
//! its own spans up with its own `path`.
//!
//! The facts are input to lowering: they name the overload each call resolved
//! to and the types it has there, so there is no lowering of TypeScript without
//! them, and a checker that fails fails the run. The checker's own diagnostics
//! are the TypeScript type errors of the type gate (`crate::type_gate`).

use std::collections::HashMap;
use std::path::Path;

use smelt_stdlib::DiagnosticCategory;
use smelt_ts_model::TsTypeFacts;
use smelt_ts_model::{TsDiagnostic, TsDiagnosticCategory};
use smelt_ts_types::UntypedPlace;

use crate::check_program::checker_location;
use crate::check_program::{CrossLanguageStubs, ModuleGraph};
use crate::lowering::{ManifestDiagnostic, Severity, source_line_column};
use crate::manifest::ManifestSource;
use crate::type_gate::LanguageCheck;

/// Code of every diagnostic this module reports; the message carries `TSnnnn`.
const CHECK_CODE: &str = "smelt::ts-check";

/// Code of a checker diagnostic that is Smelt's own resolution drift.
const DRIFT_CODE: &str = "smelt::checker-resolution-drift";

/// What the checker made of a run's TypeScript sources.
#[derive(Debug, Default)]
pub(crate) struct TsCheck {
    /// The facts lowering reads; `None` when the run has no TypeScript source.
    pub(crate) facts: Option<TsTypeFacts>,
}

impl TsCheck {
    /// The checker's verdict over `graph`, for the type gate: its errors and
    /// warnings.
    pub(crate) fn language_check(&self, graph: &ModuleGraph<'_>) -> LanguageCheck {
        self.facts.as_ref().map_or(LanguageCheck::Absent, |facts| {
            LanguageCheck::Ran(Self::diagnostics(facts, graph))
        })
    }

    /// The checker's errors and warnings over `graph`'s sources.
    fn diagnostics(facts: &TsTypeFacts, graph: &ModuleGraph<'_>) -> Vec<ManifestDiagnostic> {
        let located = graph
            .sources()
            .iter()
            .map(|source| (checker_location(source).display().to_string(), *source))
            .collect::<Vec<_>>();
        let untyped = untyped_callback_parameters(graph);
        facts
            .diagnostics
            .iter()
            .filter_map(|diagnostic| checker_diagnostic(diagnostic, &located, graph, &untyped))
            .collect()
    }
}

/// TS2339 and TS2551: a property does not exist on a type. TS7015 and TS7053: a
/// computed key is not one of a type's.
const ABSENT_MEMBER: [i32; 4] = [2339, 2551, 7015, 7053];

/// Where the package code among `sources` does not have the type it says: where it names a
/// member that the type of its object leaves out, and where a function may give something
/// else than it declares. The path of the source, and the span the checker reports.
pub(crate) fn untyped_published_places(
    facts: &TsTypeFacts,
    sources: &[&ManifestSource],
) -> Vec<(String, (u32, u32))> {
    let published = sources
        .iter()
        .filter(|source| source.published.is_some())
        .map(|source| (checker_location(source).display().to_string(), *source))
        .collect::<Vec<_>>();
    let absent = facts
        .diagnostics
        .iter()
        .filter(|diagnostic| ABSENT_MEMBER.contains(&diagnostic.code));
    absent
        .filter_map(|diagnostic| {
            let source = source_of(diagnostic.file.as_deref()?, &published)?;
            let place = (diagnostic.start?, diagnostic.end?);
            Some((source.path.display().to_string(), place))
        })
        .chain(facts.unproved_results().iter().cloned())
        .collect()
}

/// The one of `located` the checker calls `file`.
///
/// The checker's file names are program paths, which end in the source's
/// absolute path without its leading `/`.
fn source_of<'s>(
    file: &str,
    located: &[(String, &'s ManifestSource)],
) -> Option<&'s ManifestSource> {
    located
        .iter()
        .find(|(path, _)| file.ends_with(path.trim_start_matches('/')))
        .map(|(_, source)| *source)
}

/// One checker diagnostic, located in its source; a suggestion or a message
/// says nothing wrong and is dropped.
fn checker_diagnostic(
    diagnostic: &TsDiagnostic,
    located: &[(String, &ManifestSource)],
    graph: &ModuleGraph<'_>,
    untyped: &HashMap<&Path, Vec<(u32, u32)>>,
) -> Option<ManifestDiagnostic> {
    if diagnostic.code == UNUSED_EXPECT_ERROR {
        return None;
    }
    let severity = if diagnostic.category == TsDiagnosticCategory::Error {
        Severity::Error
    } else if diagnostic.category == TsDiagnosticCategory::Warning {
        Severity::Warning
    } else {
        return None;
    };
    let file = diagnostic.file.as_deref().unwrap_or_default();
    let found = source_of(file, located);
    // A diagnostic in a file the program only reads (a generated stub, a
    // module the manifest excludes, Node's declarations) is not about the
    // crate's sources; one with no file is about the whole program.
    if found.is_none() && diagnostic.file.is_some() {
        return None;
    }
    // A package's code is what runs, whatever its declarations claim of it.
    if found.is_some_and(|source| source.published.is_some()) {
        return None;
    }
    // An implicit `any` on a parameter of a callback an untyped import's call
    // receives: the dependency's types are missing, the program is not
    // ill-typed (see `smelt_frontend_ts::untyped_callback_parameter_spans`).
    if IMPLICIT_ANY_PARAMETER.contains(&diagnostic.code)
        && let (Some(source), Some(start)) = (found, diagnostic.start)
        && untyped
            .get(source.path.as_path())
            .is_some_and(|spans| spans.iter().any(|(from, to)| (*from..*to).contains(&start)))
    {
        return None;
    }
    // A package that is not installed where this source looks for it is a dynamic
    // value here, also when another source has it and its types.
    if let Some((source, specifier)) = found.zip(unresolved_specifier(diagnostic))
        && source
            .unresolved_packages
            .iter()
            .any(|package| package == specifier)
    {
        return None;
    }
    let (line, column) = found
        .zip(diagnostic.start)
        .and_then(|(source, start)| source_line_column(&source.source, start))
        .unzip();
    let drifted = found
        .zip(unresolved_specifier(diagnostic))
        .filter(|(source, specifier)| graph.resolved_specifier(&source.path, specifier))
        .map(|(_, specifier)| specifier);
    let (code, message) = drifted.map_or_else(
        || {
            let text = format!("TS{}: {}", diagnostic.code, diagnostic.message);
            // An error in a typed version is the typed version's to fix, as
            // a frontend rejection of it is.
            let message = found.and_then(|source| source.typed_version.as_deref()).map_or(text.clone(), |origin| {
                format!(
                    "{text} (in the typed version of '{name}' in {shown}; fix it, or remove it to compile '{name}' untyped)",
                    name = origin.name,
                    shown = origin.shown,
                )
            });
            (CHECK_CODE, message)
        },
        |specifier| {
            (
                DRIFT_CODE,
                format!(
                    "internal error: the TypeScript checker cannot resolve `{specifier}`, which Smelt resolved; \
                     the checker's program must hold every module Smelt resolves (a Smelt bug, not a type error)"
                ),
            )
        },
    );
    Some(ManifestDiagnostic {
        file: found.map_or_else(
            || file.to_owned(),
            |source| source.path.display().to_string(),
        ),
        category: DiagnosticCategory::TypeCheck,
        code,
        message,
        line,
        column,
        severity: Some(severity),
    })
}

/// TS7006 and TS7031: a parameter, or a destructured element of one,
/// "implicitly has an 'any' type".
const IMPLICIT_ANY_PARAMETER: [i32; 2] = [7006, 7031];

/// For each source that imports an untyped package (one Smelt resolved to
/// nothing, `ManifestSource::unresolved_packages`), the parameter ranges of
/// the callbacks its calls receive.
fn untyped_callback_parameters<'graph>(
    graph: &ModuleGraph<'graph>,
) -> HashMap<&'graph Path, Vec<(u32, u32)>> {
    graph
        .sources()
        .iter()
        .filter(|source| !source.unresolved_packages.is_empty())
        .map(|source| {
            let modules = source
                .unresolved_packages
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            (
                source.path.as_path(),
                smelt_frontend_ts::untyped_callback_parameter_spans(&source.source, &modules),
            )
        })
        .collect()
}

/// TS2578, "Unused '@ts-expect-error' directive": not a type error in the
/// program, so never one the gate counts.
///
/// A `@ts-expect-error` asserts an error under the PROJECT's compiler options
/// (remeda's `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`), and
/// Smelt checks every program under its own fixed profile, whose types are
/// the ones lowering reads. Under that profile the expected error may not
/// occur; the directive is then unused, which says nothing about whether the
/// program is well typed. An error the directive does suppress is still
/// suppressed, as the source asks.
const UNUSED_EXPECT_ERROR: i32 = 2578;

/// The specifier a "cannot find module" diagnostic names (TS2307, TS2792).
fn unresolved_specifier(diagnostic: &TsDiagnostic) -> Option<&str> {
    if !matches!(diagnostic.code, 2307_i32 | 2792_i32) {
        return None;
    }
    let (_, rest) = diagnostic.message.split_once('\'')?;
    rest.split_once('\'').map(|(specifier, _)| specifier)
}

/// Type-checks the TypeScript sources of `graph` as one program, the one
/// [`crate::check_program::typescript_program`] generates from it.
///
/// Facts are filed under each source's path exactly as lowered.
///
/// # Errors
/// When the checker fails.
pub(crate) fn analyze_graph(
    graph: &ModuleGraph<'_>,
    stubs: &CrossLanguageStubs,
) -> Result<Analysis, Box<dyn std::error::Error>> {
    if !graph
        .sources()
        .iter()
        .any(|source| source.lang.is_typescript())
    {
        return Ok(Analysis::Checked(Box::default()));
    }
    let program = crate::check_program::typescript_program(graph, stubs);
    let analysis = crate::timing::measure("manifest.ts7_check", || {
        smelt_ts_types::analyze_published(program, smelt_ts_types::Spellings::Omitted)
    })
    .map_err(|error| format!("the TypeScript checker failed: {error}"))?;
    Ok(match analysis {
        smelt_ts_types::Analysis::Facts(facts) => Analysis::Checked(Box::new(TsCheck {
            facts: Some(*facts),
        })),
        smelt_ts_types::Analysis::Contradicted(places) => Analysis::Contradicted(places),
    })
}

/// What [`analyze_graph`] answers.
pub(crate) enum Analysis {
    /// What the checker made of the sources.
    Checked(Box<TsCheck>),
    /// The types that packages declare and their code contradicts. They have to go
    /// before the sources are checked ([`crate::published_javascript::forget_types`]).
    Contradicted(Vec<UntypedPlace>),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run without TypeScript sources has nothing to vouch for.
    #[test]
    fn no_sources_is_absent() {
        assert!(matches!(
            TsCheck::default().language_check(&ModuleGraph::new(&[])),
            LanguageCheck::Absent
        ));
    }
}
