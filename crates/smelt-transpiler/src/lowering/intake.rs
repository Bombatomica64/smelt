//! What a run makes of its sources before MIR: what it takes in, what it does
//! not find, what the checkers leave open and what the frontends reject.
//!
//! A measurement of MIR says nothing about a source that never became MIR, so
//! a report over whole programs reads this beside it.

use std::collections::BTreeMap;

use smelt_hir::{FileId, Span};
use smelt_ts_model::TsTypeFacts;

use super::{LoweredCrate, ManifestDiagnostic, ManifestLowering, ReadyLowering};

/// One source a run lowers.
pub(crate) struct TakenSource {
    /// Its path, as the lowered module and its diagnostics spell it.
    pub(crate) path: String,
    /// Whether the manifest's `test-globs` selected it.
    pub(crate) is_test: bool,
    /// The packages it imports that resolved to nothing: the frontends read
    /// what comes from them as dynamic values.
    pub(crate) missing_packages: Vec<String>,
    /// The text it is lowered from.
    pub(crate) text: String,
}

/// The TypeScript checker's types, by the places of a lowered crate.
#[derive(Default)]
pub(crate) struct CheckerTypes {
    /// The facts; `None` without a TypeScript source.
    facts: Option<TsTypeFacts>,
    /// The path each file's facts are filed under.
    paths: BTreeMap<u32, String>,
}

impl CheckerTypes {
    /// The shape of the checker's type at `span`: of the annotation there, else
    /// of the value. `None` where it has neither, as in Python.
    pub(crate) fn at(&self, span: Span) -> Option<String> {
        let facts = self.facts.as_ref()?;
        let path = self.paths.get(&span.file.0)?;
        let id = facts
            .type_node_id_at(path, span.start, span.end)
            .or_else(|| facts.type_id_at(path, span.start, span.end))?;
        Some(crate::ts7_parity::ts_shape(facts, id))
    }
}

impl ManifestLowering<'_> {
    /// The sources of the run.
    pub(crate) fn taken_sources(&self) -> Vec<TakenSource> {
        self.sources
            .iter()
            .map(|source| TakenSource {
                path: source.path.display().to_string(),
                is_test: source.is_test,
                missing_packages: source.unresolved_packages.clone(),
                text: source.source.clone(),
            })
            .collect()
    }

    /// The project's sources no entry or test of the run reaches.
    pub(crate) fn unreached_sources(&self) -> usize {
        self.outside_crate.len()
    }
}

impl ReadyLowering<'_> {
    /// What the checkers reported about the sources.
    pub(crate) fn checker_diagnostics(&self) -> Vec<ManifestDiagnostic> {
        self.report.diagnostics()
    }

    /// [`Self::lower`], with the checker's types beside the crate.
    pub(crate) fn lower_with_checker_types(
        self,
    ) -> Result<(LoweredCrate, CheckerTypes), Box<dyn std::error::Error>> {
        let lowered = super::lower_run(&self.run, self.module_inputs())?;
        let paths = self
            .run
            .file_ids
            .iter()
            .zip(&self.run.sources)
            .map(|(FileId(id), source)| (*id, source.path.display().to_string()))
            .collect();
        let types = CheckerTypes {
            facts: self.ts_check.facts,
            paths,
        };
        Ok((lowered, types))
    }
}
