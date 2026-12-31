//! The `ty` database Smelt asks about the types of Python programs.
//!
//! This follows the public database composition demonstrated by
//! `ty_python_semantic`'s `TestDb`, and deliberately omits project/config
//! discovery: the program's files are laid out in memory, and ty's default
//! analysis settings plus its vendored typeshed are the rest of the environment.
//!
//! A thread keeps its database from one question to the next. Most of the work
//! of a small program is reading typeshed, and a build asks twice, to check the
//! program and to resolve its types. ty is incremental: it asks again only what
//! the files that changed may have changed.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use ruff_db::Db as RuffDb;
use ruff_db::diagnostic::Diagnostic;
use ruff_db::files::{File, Files};
use ruff_db::system::{InMemorySystem, System, SystemPath, SystemPathBuf};
use ruff_db::vendored::VendoredFileSystem;
use ty_module_resolver::{Db as ModuleResolverDb, SearchPathSettings, SearchPaths};
use ty_python_core::ProgramFile;
use ty_python_core::platform::PythonPlatform;
use ty_python_core::program::{FallibleStrategy, Program, ProgramSettings};
use ty_python_semantic::dependency::DependencyMetadata;
use ty_python_semantic::lint::{LintRegistry, RuleSelection};
use ty_python_semantic::{AnalysisSettings, Db as SemanticDb, default_lint_registry};
use ty_site_packages::PythonVersionWithSource;

/// Concrete salsa database for Smelt's ty-backed type inference.
#[salsa::db]
#[derive(Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent module consumes this focused private-module implementation"
)]
pub(crate) struct SmeltTyDb {
    /// Incremental query storage required by salsa.
    storage: salsa::Storage<Self>,
    /// Ruff's interned source-file registry.
    files: Arc<Files>,
    /// The files of the program, in memory.
    system: InMemorySystem,
    /// What `system` holds.
    laid_out: BTreeMap<SystemPathBuf, String>,
    /// Typeshed and other files embedded by ty.
    vendored: VendoredFileSystem,
    /// Default lint selection required by the semantic database interface.
    rule_selection: Arc<RuleSelection>,
    /// Default inference and diagnostic analysis settings.
    analysis_settings: Arc<AnalysisSettings>,
    /// Program-wide settings (Python version/platform and resolved search
    /// paths) this database's [`Program`] is derived from.
    ///
    /// The `Program` is not a database-global singleton; it is interned on demand
    /// from these settings (see [`Self::program`]).
    program_settings: ProgramSettings,
}

thread_local! {
    /// The database the last question on this thread was asked of.
    static LAST: RefCell<Option<SmeltTyDb>> = const { RefCell::new(None) };
}

/// Asks `question` of a program that consists of `files` and resolves its
/// modules from `roots`.
///
/// A question that fails or panics takes the database with it.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent module consumes this focused private-module implementation"
)]
pub(crate) fn ask<T>(
    files: BTreeMap<SystemPathBuf, String>,
    roots: Vec<SystemPathBuf>,
    question: impl FnOnce(&SmeltTyDb) -> Result<T>,
) -> Result<T> {
    let mut db = LAST.take().map_or_else(SmeltTyDb::new, Ok)?;
    db.lay_out(files, roots)?;
    let answer = question(&db)?;
    LAST.set(Some(db));
    Ok(answer)
}

/// ty's search paths for first-party modules under `roots`, and typeshed.
fn search_paths(
    roots: Vec<SystemPathBuf>,
    system: &InMemorySystem,
    vendored: &VendoredFileSystem,
) -> Result<SearchPaths> {
    SearchPathSettings::new(roots)
        .to_search_paths(system, vendored, &FallibleStrategy)
        .context("initialize ty search paths")
}

impl SmeltTyDb {
    /// A database with no program.
    fn new() -> Result<Self> {
        let system = InMemorySystem::default();
        let vendored = ty_vendored::file_system().clone();
        Ok(Self {
            storage: salsa::Storage::new(None),
            files: Arc::default(),
            program_settings: ProgramSettings {
                python_version: PythonVersionWithSource::default(),
                python_platform: PythonPlatform::default(),
                search_paths: search_paths(Vec::new(), &system, &vendored)?,
                // Smelt resolves one source tree against the vendored
                // typeshed; it never discovers a virtual or system Python
                // environment (no site-packages), so there is none to record.
                python_environment: Ok(None),
            },
            system,
            laid_out: BTreeMap::new(),
            vendored,
            rule_selection: RuleSelection::from_registry(default_lint_registry()).into(),
            analysis_settings: AnalysisSettings::default().into(),
        })
    }

    /// Makes `files` the only ones there are besides typeshed, and `roots` the
    /// directories first-party modules resolve from, in order (the `sys.path`
    /// entries of the program).
    fn lay_out(
        &mut self,
        files: BTreeMap<SystemPathBuf, String>,
        roots: Vec<SystemPathBuf>,
    ) -> Result<()> {
        if self.laid_out != files {
            self.system.fs().remove_all();
            self.system
                .fs()
                .write_files_all(files.iter())
                .context("lay out the program for ty")?;
            Files::sync_all(self);
            self.laid_out = files;
        }
        self.program_settings.search_paths = search_paths(roots, &self.system, &self.vendored)?;
        Ok(())
    }

    /// Intern this database's [`Program`] from its stored settings.
    ///
    /// ty's own project/test databases memoize this behind a salsa-tracked
    /// query because interning a program hashes every search path. Smelt's
    /// programs have few (their source directories and typeshed), so interning
    /// directly is cheap and avoids depending on ty's `testing`-gated
    /// `TestProgramDb` helper.
    pub(crate) fn program(&self) -> Program<'_> {
        Program::from_settings(self, &self.program_settings)
    }
}

#[salsa::db]
impl RuffDb for SmeltTyDb {
    fn vendored(&self) -> &VendoredFileSystem {
        &self.vendored
    }

    fn system(&self) -> &dyn System {
        &self.system
    }

    fn files(&self) -> &Files {
        &self.files
    }
}

#[salsa::db]
impl ty_python_core::Db for SmeltTyDb {
    fn should_check_file(&self, file: File) -> bool {
        !file.path(self).is_vendored_path()
    }
}

// A marker trait since ty 0.0.10: module resolution is driven by the per-file
// `ResolverEnvironment` carried on `ProgramFile` rather than by a database-wide
// `search_paths()` accessor.
#[salsa::db]
impl ModuleResolverDb for SmeltTyDb {}

#[salsa::db]
impl SemanticDb for SmeltTyDb {
    /// ty's own whole-file check: syntax errors plus every type diagnostic.
    ///
    /// Type resolution never calls this; [`crate::check_sources`] does, so a
    /// build can refuse ill-typed Python before lowering trusts its types.
    /// A vendored (typeshed) file is not the program's, and is not checked.
    fn check_file(&self, file: File) -> Vec<Diagnostic> {
        if !ty_python_core::Db::should_check_file(self, file) {
            return Vec::new();
        }
        ty_python_semantic::check_file_unwrap(self, self.program_file(file))
    }

    fn program_file(&self, file: File) -> ProgramFile<'_> {
        self.program().program_file(self, file)
    }

    // Every input in this database belongs to the same temporary project,
    // even when imports resolve through several source roots.
    fn project_root(&self, _file: File) -> &SystemPath {
        SystemPath::new(super::check::PROGRAM_ROOT)
    }

    fn python_version_with_source(&self, _file: File) -> &PythonVersionWithSource {
        &self.program_settings.python_version
    }

    fn rule_selection(&self, _file: File) -> &RuleSelection {
        &self.rule_selection
    }

    fn lint_registry(&self) -> &LintRegistry {
        default_lint_registry()
    }

    fn analysis_settings(&self, _file: File) -> &AnalysisSettings {
        &self.analysis_settings
    }

    /// Smelt reads no package-manager lockfile, so no file has dependency
    /// metadata (ty uses it only to attribute imports to distributions).
    fn dependency_metadata(&self, _file: File) -> Option<&DependencyMetadata> {
        None
    }

    fn verbose(&self) -> bool {
        false
    }

    /// Smelt is a batch compiler with no editor session, so no file is ever
    /// "open"; ty only uses this to collect string-literal completions.
    fn is_open_file(&self, _file: File) -> bool {
        false
    }

    fn dyn_clone(&self) -> Box<dyn SemanticDb> {
        Box::new(self.clone())
    }
}

#[salsa::db]
impl salsa::Database for SmeltTyDb {}
