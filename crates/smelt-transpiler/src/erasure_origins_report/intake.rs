//! What became of the sources of an input before anything of it was measured.
//!
//! The erased uses are those of optimized MIR. A source a frontend rejects, a
//! package that is not installed and a type the checker does not find leave no
//! use there, or leave one whose cause is not Smelt's, so they are reported
//! apart. An input that stops before MIR is an entry of the report with the
//! stage it stopped at, not the end of the run.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;
use smelt_hir::Item;

use crate::{
    CliResult,
    call_attribution_report::package_path,
    config::Config,
    file_sections::{FileKind, display_relative},
    lowering::{
        CheckerTypes, LoweredCrate, ManifestDiagnostic, ManifestLowering, QuietPanics, TakenSource,
    },
    package_sources::ResolvedPackage,
    report::bump,
    source_files::{discover_source_files, exclusion_base, manifest_relative_path},
};

/// A stage an input can stop at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Stage {
    /// Finding the sources, or running definition-time code.
    Resolve,
    /// The type checkers.
    Check,
    /// A frontend, from source to HIR.
    Lower,
    /// From HIR to optimized MIR.
    Mir,
    /// Deciding the Rust representation, or writing it.
    Emit,
}

/// Where an input stopped.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Stop {
    /// The stage.
    pub(super) stage: Stage,
    /// What it said.
    pub(super) message: String,
}

/// One construct a frontend rejected.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Rejection {
    /// The file.
    pub(super) file: String,
    /// The line, when the frontend gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) line: Option<u32>,
    /// The kind of blocker.
    pub(super) category: String,
    /// Its code.
    pub(super) code: String,
    /// What it said.
    pub(super) message: String,
}

/// How many files an input has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileCounts {
    /// Source files under the manifest's roots; absent for a source program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) found: Option<usize>,
    /// Lowered files that are no tests.
    pub(super) library: usize,
    /// Lowered files the manifest's `test-globs` selected.
    pub(super) test: usize,
    /// Files under the roots that no entry or test reaches.
    pub(super) unreached: usize,
}

/// What an input's sources became.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Intake {
    /// Where it stopped; absent when it was measured and emitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) stopped: Option<Stop>,
    /// A digest of every source text and its name: two runs over one pin have
    /// the same.
    pub(super) sources: String,
    /// Its files.
    pub(super) files: FileCounts,
    /// The test cases found in the test files.
    pub(super) test_cases: usize,
    /// The test files no test case was found in.
    pub(super) tests_without_cases: Vec<String>,
    /// What the frontends rejected.
    pub(super) rejected: Vec<Rejection>,
    /// The packages that resolved to nothing, with the files importing them.
    pub(super) missing_packages: BTreeMap<String, BTreeSet<String>>,
    /// What the checkers reported, by code (`TS2307`): how many times.
    pub(super) checker: BTreeMap<String, usize>,
}

/// An input that lowered.
pub(super) struct TakenIn {
    /// The crate.
    pub(super) lowered: LoweredCrate,
    /// The checker's types over it.
    pub(super) types: CheckerTypes,
}

/// What an input names.
pub(super) enum Source<'input> {
    /// A manifest and the configuration read from it.
    Manifest(&'input Config, &'input Path),
    /// A source program.
    File(&'input str),
}

impl Source<'_> {
    /// Resolve what a build of it lowers.
    fn run(&self) -> CliResult<ManifestLowering<'_>> {
        match self {
            Self::Manifest(config, path) => ManifestLowering::for_manifest(config, path),
            Self::File(name) => ManifestLowering::for_program(name),
        }
    }

    /// Resolve it to enumerate what is rejected, running no definition-time
    /// code the host cannot run.
    fn scan(&self) -> CliResult<ManifestLowering<'_>> {
        match self {
            Self::Manifest(config, path) => ManifestLowering::for_blocker_scan(config, path),
            Self::File(name) => ManifestLowering::for_file(name),
        }
    }

    /// The directory its files are named relative to.
    pub(super) fn base(&self) -> PathBuf {
        match self {
            Self::Manifest(_, path) => {
                exclusion_base(path.parent().unwrap_or_else(|| Path::new(".")))
            }
            Self::File(_) => exclusion_base(Path::new(".")),
        }
    }

    /// The source files under a manifest's roots.
    fn found(&self) -> CliResult<Option<usize>> {
        match self {
            Self::Manifest(config, path) => {
                let dir = path.parent().unwrap_or_else(|| Path::new("."));
                Ok(Some(discover_source_files(config, dir)?.len()))
            }
            Self::File(_) => Ok(None),
        }
    }
}

/// Run `stage`, turning a panic into an error with its message.
pub(super) fn guarded<T>(stage: impl FnOnce() -> CliResult<T>) -> CliResult<T> {
    let _quiet = QuietPanics::install();
    catch_unwind(AssertUnwindSafe(stage)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("no message");
        Err(format!("panicked: {message}").into())
    })
}

impl Intake {
    /// Lower `source`, noting what became of its sources. `None` when it
    /// stopped before HIR.
    ///
    /// # Errors
    ///
    /// When its files cannot be listed.
    pub(super) fn of(
        source: &Source<'_>,
        packages: &[ResolvedPackage],
    ) -> CliResult<(Self, Option<TakenIn>)> {
        let names = Names {
            base: source.base(),
            packages,
        };
        let mut intake = Self::default();
        intake.files.found = source.found()?;
        let taken = intake.lower(source, &names);
        if taken.is_none() {
            intake.rejections(source, &names);
        }
        Ok((intake, taken))
    }

    /// Note that the input stopped at `stage`.
    pub(super) fn stop(&mut self, stage: Stage, error: &dyn std::fmt::Display) {
        self.stopped.get_or_insert_with(|| Stop {
            stage,
            message: error.to_string(),
        });
    }

    /// `result`, noting where it stopped when it is an error.
    pub(super) fn reached<T>(&mut self, stage: Stage, result: CliResult<T>) -> Option<T> {
        result.map_err(|error| self.stop(stage, &error)).ok()
    }

    /// Lower `source` as a build does.
    fn lower(&mut self, source: &Source<'_>, names: &Names<'_>) -> Option<TakenIn> {
        let run = self.reached(Stage::Resolve, guarded(|| source.run()))?;
        self.note_sources(&run.taken_sources(), run.unreached_sources(), names);
        let checked = self.reached(Stage::Check, guarded(|| run.check()))?;
        let ready = checked.into_measured();
        self.note_checkers(&ready.checker_diagnostics());
        let (lowered, types) =
            self.reached(Stage::Lower, guarded(|| ready.lower_with_checker_types()))?;
        self.note_tests(&lowered, names);
        Some(TakenIn { lowered, types })
    }

    /// Note the files a run takes in and the packages it does not find.
    fn note_sources(&mut self, sources: &[TakenSource], unreached: usize, names: &Names<'_>) {
        let mut digest = sha2::Sha256::new();
        for source in sources {
            let shown = names.shown(&source.path);
            let counted = if source.is_test {
                &mut self.files.test
            } else {
                &mut self.files.library
            };
            *counted = counted.saturating_add(1);
            for package in &source.missing_packages {
                self.missing_packages
                    .entry(package.clone())
                    .or_default()
                    .insert(shown.clone());
            }
            digest.update(shown.as_bytes());
            digest.update([0]);
            digest.update(source.text.as_bytes());
            digest.update([0]);
        }
        self.files.unreached = unreached;
        self.sources = hex::encode(digest.finalize());
    }

    /// Note what the checkers reported.
    fn note_checkers(&mut self, diagnostics: &[ManifestDiagnostic]) {
        for diagnostic in diagnostics {
            // The TypeScript checker's own code leads its message.
            let code = diagnostic
                .message
                .split_once(':')
                .map(|(code, _)| code)
                .filter(|code| code.starts_with("TS"))
                .unwrap_or(diagnostic.code);
            bump(&mut self.checker, code.to_owned(), 1);
        }
    }

    /// Note the test cases of `lowered`.
    fn note_tests(&mut self, lowered: &LoweredCrate, names: &Names<'_>) {
        let mut cases = BTreeMap::<u32, usize>::new();
        for item in &lowered.krate.items {
            if let Item::Function(function) = item
                && function.is_test
            {
                bump(&mut cases, function.span.file.0, 1);
            }
        }
        self.test_cases = cases.values().sum();
        self.tests_without_cases = lowered
            .krate
            .modules
            .iter()
            .filter(|module| lowered.sources.kind(module.source.file) == FileKind::Test)
            .filter(|module| !cases.contains_key(&module.source.file.0))
            .map(|module| names.shown(&module.source.path))
            .collect();
        self.tests_without_cases.sort();
    }

    /// Note everything the frontends reject in `source`.
    fn rejections(&mut self, source: &Source<'_>, names: &Names<'_>) {
        let found = guarded(|| source.scan()?.check()?.into_measured().diagnostics(None));
        // The scan failing says the same as the stop already noted.
        self.rejected = found
            .unwrap_or_default()
            .into_iter()
            .map(|diagnostic| Rejection {
                file: names.shown(&diagnostic.file),
                line: diagnostic.line,
                category: diagnostic.category.as_str().to_owned(),
                code: diagnostic.code.to_owned(),
                message: diagnostic.message,
            })
            .collect();
        self.rejected.sort();
    }
}

/// What names the files of an input.
struct Names<'input> {
    /// The directory its own files are named relative to.
    base: PathBuf,
    /// The packages it takes in.
    packages: &'input [ResolvedPackage],
}

impl Names<'_> {
    /// The name the file at `path` is shown under.
    fn shown(&self, path: &str) -> String {
        let file = Path::new(path);
        package_path(file, self.packages)
            .unwrap_or_else(|| display_relative(&manifest_relative_path(file, &self.base)))
    }
}
