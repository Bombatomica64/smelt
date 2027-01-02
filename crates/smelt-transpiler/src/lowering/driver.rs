//! The manifest lowering driver as an explicit state machine.
//!
//! Lowering a manifest moves through three phases, each its own type, so a
//! phase can only be entered from the one before it:
//!
//! 1. [`ManifestSeed`]: crate-wide facts scanned once from the WHOLE ordered
//!    source list (host-global writes, ambiguous type renames, module
//!    identities, project sources the crate lacks). They are fixed before any
//!    file lowers, so no answer depends on lowering order.
//! 2. [`SeededLowering`]: one TypeScript [`smelt_frontend_ts::HirCtx`] carrying
//!    the seed plus empty Python accumulators; nothing is predeclared yet.
//! 3. [`PredeclaredLowering`]: type declarations predeclared; files lower one by
//!    one into the same context.
//!
//! The TypeScript context is kept alive across every file instead of being
//! rebuilt per file from a mirror struct, so no field can be silently reset by
//! a forgotten copy. A frontend panic leaves the context in an unknown state;
//! the recoverable driver models that as [`RecoverableLowering::Poisoned`]
//! rather than an `Option<Crate>` taken and maybe put back.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io,
};

use smelt_frontend_ts::ModuleKey;
use smelt_hir::endless_params::EndlessParams;
use smelt_hir::{FileId, Item, ModuleId};

use super::{
    ManifestDiagnostic, SourceLang, manifest_declared_type_names, manifest_diagnostics,
    manifest_module_identities, manifest_type_renames, scan_makes_iterators,
    scan_sets_integrity_levels, scan_written_host_globals,
};
use crate::manifest::ManifestSource;
use crate::python::{PyEnumClasses, PyModuleNamespaces, PyProgramClasses};

/// Crate-wide facts computed once, before predeclaration, from every source.
pub(super) struct ManifestSeed {
    /// Modeled host constructor names reassigned via `globalThis.<Name> =`
    /// anywhere in the crate; see `HirCtx::written_host_globals`.
    written_host_globals: HashSet<String>,
    /// Whether any source sets an object integrity level; see
    /// `HirCtx::sets_integrity_levels`.
    sets_integrity_levels: bool,
    /// Whether any source makes an iterator of its own; see
    /// `HirCtx::makes_iterators`.
    makes_iterators: bool,
    /// The members of `process` the sources name; see
    /// `HirCtx::named_process_members`.
    named_process_members: HashSet<&'static str>,
    /// Project source files the dependency closure did not reach; see
    /// `HirCtx::project_sources_outside_crate`.
    project_sources_outside_crate: HashSet<String>,
    /// Rust-facing class names for names declared by more than one module;
    /// see `HirCtx::type_renames`.
    type_renames: HashMap<ModuleKey, HashMap<String, String>>,
    /// Every top-level type name of the crate; see
    /// `HirCtx::top_level_type_names`.
    top_level_type_names: HashSet<String>,
    /// Crate-unique module identity per module path; see
    /// `HirCtx::module_identities`.
    module_identities: HashMap<String, String>,
}

impl ManifestSeed {
    /// Scan the ordered manifest sources for every seed-once fact.
    ///
    /// `module_names` and `outside_crate` are the caller's: the first decides the
    /// entry module, the second needs the manifest configuration.
    pub(super) fn scan(
        sources: &[&ManifestSource],
        module_names: &[String],
        outside_crate: HashSet<String>,
    ) -> Self {
        let declared = manifest_declared_type_names(sources);
        Self {
            written_host_globals: scan_written_host_globals(sources),
            sets_integrity_levels: scan_sets_integrity_levels(sources),
            makes_iterators: scan_makes_iterators(sources),
            named_process_members: ["stdout", "stderr", "env", "argv"]
                .into_iter()
                .filter(|name| {
                    sources
                        .iter()
                        .any(|source| source.lang.is_typescript() && source.source.contains(name))
                })
                .collect(),
            project_sources_outside_crate: outside_crate,
            type_renames: manifest_type_renames(sources, &declared),
            top_level_type_names: declared
                .into_iter()
                .flat_map(|module| module.declared)
                .map(|name| name.path)
                .collect(),
            module_identities: manifest_module_identities(sources, module_names),
        }
    }
}

/// Python cross-file accumulators carried between manifest entries.
#[derive(Default)]
struct PyLoweringState {
    /// Python module/package namespaces visible through `import package`.
    module_namespaces: PyModuleNamespaces,
    /// The Python `Enum` classes visible to later manifest entries.
    enum_classes: PyEnumClasses,
    /// The classes of every Python module, read before any is lowered.
    program_classes: PyProgramClasses,
}

/// A lowering context holding the seed, before type declarations are predeclared.
pub(super) struct SeededLowering {
    /// TypeScript frontend context; owns the shared HIR crate.
    ts: smelt_frontend_ts::HirCtx,
    /// The Python classes that no container keeps the instances of.
    left_out: BTreeSet<String>,
    /// [`super::ManifestLowering::is_imported_elsewhere`].
    is_imported_elsewhere: bool,
}

impl SeededLowering {
    /// Start a fresh crate with the seed installed in the TypeScript context.
    pub(super) fn new(seed: ManifestSeed) -> Self {
        // Assigned onto a fresh context rather than built with struct-update
        // syntax: the context keeps private lookup state of its own.
        let mut ts = smelt_frontend_ts::HirCtx::new();
        ts.written_host_globals = seed.written_host_globals;
        ts.sets_integrity_levels = seed.sets_integrity_levels;
        ts.makes_iterators = seed.makes_iterators;
        ts.named_process_members = seed.named_process_members;
        ts.project_sources_outside_crate = seed.project_sources_outside_crate;
        ts.type_renames = seed.type_renames;
        ts.top_level_type_names = seed.top_level_type_names;
        ts.module_identities = seed.module_identities;
        Self {
            ts,
            left_out: BTreeSet::new(),
            is_imported_elsewhere: false,
        }
    }

    /// Tell which records own what they declare and no more, where that is known.
    pub(super) fn with_closed_records(mut self, records: Option<&BTreeSet<String>>) -> Self {
        self.ts.closed_records = records.map(|names| names.iter().cloned().collect());
        self
    }

    /// Tell which records are asked what they own where their properties are listed.
    pub(super) fn with_asked_records(mut self, records: &BTreeSet<String>) -> Self {
        self.ts.asked_records.clone_from(records);
        self
    }

    /// Erase the type parameters `endless` in every type of what declares them.
    pub(super) fn with_endless_params(mut self, endless: &EndlessParams) -> Self {
        endless.erase_in(&mut self.ts.krate);
        self.ts.endless_params = endless.clone();
        self
    }

    /// Spell declaration-derived names from `directory`, the manifest's.
    pub(super) fn in_project(mut self, directory: &std::path::Path) -> Self {
        self.ts.project_dir = directory.to_path_buf();
        self
    }

    /// Tell whether code that is not TypeScript of this run can import what it exports.
    pub(super) const fn imported_elsewhere(mut self, is_imported_elsewhere: bool) -> Self {
        self.is_imported_elsewhere = is_imported_elsewhere;
        self
    }

    /// Let no container of a Python module keep the instances of the classes `left_out`.
    pub(super) fn leaving_out(mut self, left_out: &BTreeSet<String>) -> Self {
        self.left_out.clone_from(left_out);
        self
    }

    /// Predeclare type aliases and class method surfaces across the TypeScript manifest.
    ///
    /// This gives strongly connected import components the same declaration
    /// visibility as TypeScript: a barrel cycle may affect runtime
    /// initialization order, but it does not hide a type alias declared by
    /// another module. `ts_facts` are the checker facts the module lowerings
    /// read, so a predeclared surface takes the same inferred types.
    pub(super) fn predeclare(
        mut self,
        sources: &[&ManifestSource],
        file_ids: &[FileId],
        ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    ) -> Result<PredeclaredLowering, Box<dyn std::error::Error>> {
        // Which arrow-valued class fields lower as methods is a question about
        // every module's writes, so it is answered before any is lowered.
        let typescript_paths: Vec<(String, &str)> = sources
            .iter()
            .filter(|source| source.lang.is_typescript())
            .map(|source| (source.path.display().to_string(), source.source.as_str()))
            .collect();
        let typescript: Vec<(&str, &str)> = typescript_paths
            .iter()
            .map(|(path, source)| (path.as_str(), *source))
            .collect();
        self.ts
            .decide_own_method_fields(&typescript, ts_facts, self.is_imported_elsewhere);
        // So is whether a Python class attribute has one value.
        let python: Vec<&ManifestSource> = sources
            .iter()
            .copied()
            .filter(|source| source.lang == SourceLang::Python)
            .collect();
        // What every module imports, exports and names statically, for EVERY
        // source first: a surface below may name a declaration of another
        // module, possibly one ordered later in an import cycle.
        for (source, file_id) in sources.iter().zip(file_ids) {
            if source.lang.is_typescript() {
                let path = source.path.display().to_string();
                let importer = self.ts.module_key(&path);
                let targets = source
                    .resolved_imports
                    .iter()
                    .map(|import| {
                        let target = self.ts.module_key(&import.target.display().to_string());
                        (import.specifier.as_str(), import.by, target)
                    })
                    .collect::<Vec<_>>();
                let absent = source.absent_modules.iter().cloned();
                self.ts.module_graph.record_absent(&importer, absent);
                self.ts.module_graph.resolve_imports(importer, targets);
                smelt_frontend_ts::record_module_declarations(
                    &source.source,
                    *file_id,
                    &path,
                    &mut self.ts,
                );
            }
        }
        let paths: Vec<String> = sources
            .iter()
            .map(|source| source.path.display().to_string())
            .collect();
        let named = |positions: &[usize]| -> Vec<&str> {
            positions
                .iter()
                .filter_map(|position| paths.get(*position).map(String::as_str))
                .collect()
        };
        let typescript_sources: Vec<(&str, &str, FileId)> = sources
            .iter()
            .zip(file_ids)
            .zip(&paths)
            .filter(|((source, _), _)| source.lang.is_typescript())
            .map(|((source, file_id), path)| (path.as_str(), source.source.as_str(), *file_id))
            .collect();
        if let Some(facts) = ts_facts {
            for (path, place) in crate::ts_facts::untyped_published_places(facts, sources) {
                self.ts.record_untyped_place(&path, place);
            }
        }
        smelt_frontend_ts::record_prototype_members(&typescript_sources, ts_facts, &mut self.ts);
        let loaded: Vec<_> = super::ImportGraph::of(sources)
            .loaded()
            .iter()
            .map(|loaded| smelt_frontend_ts::LoadedModule {
                order: named(&loaded.order),
                running: named(&loaded.running),
                cyclic: loaded.cyclic,
            })
            .collect();
        let asked_for: Vec<&str> = loaded
            .iter()
            .filter_map(|module| module.order.last().copied())
            .chain(
                sources
                    .iter()
                    .flat_map(|source| source.loaded_host_modules.iter().map(String::as_str)),
            )
            .collect();
        smelt_frontend_ts::record_loaded_modules(
            &typescript_sources,
            &asked_for,
            ts_facts,
            &mut self.ts,
        );
        smelt_frontend_ts::record_replaced_classes(&typescript_sources, ts_facts, &mut self.ts);
        smelt_frontend_ts::record_class_copies(&typescript_sources, &mut self.ts);
        let mut early = HashMap::<_, Vec<_>>::new();
        for (importer, module) in self
            .ts
            .find_early_declarations(typescript_paths.iter().map(|(path, _)| path.as_str()))
        {
            let declared = sources
                .iter()
                .zip(file_ids)
                .find(|(source, _)| source.path.display().to_string() == module);
            if let Some((source, file_id)) = declared {
                early
                    .entry(importer)
                    .or_default()
                    .push(((*source).clone(), *file_id));
            }
        }
        let runs: Vec<_> = super::program_runs(sources)
            .iter()
            .map(|(roots, order)| smelt_frontend_ts::ProgramRun {
                roots: named(roots),
                public: roots.iter().any(|root| {
                    sources
                        .get(*root)
                        .is_some_and(|source| source.is_entry || !source.is_test)
                }),
                order: named(order),
            })
            .collect();
        self.ts.record_runs(&runs);
        // A read can run before what it reads is initialized through an import
        // cycle, and also within one module: a call its evaluation makes before
        // a declaration the called function reads.
        for (source, file_id) in sources.iter().zip(file_ids) {
            if source.lang.is_typescript() {
                let path = source.path.display().to_string();
                smelt_frontend_ts::record_module_references(
                    &source.source,
                    *file_id,
                    &path,
                    &mut self.ts,
                );
            }
        }
        self.ts.find_early_reads(
            typescript_paths.iter().map(|(path, _)| path.as_str()),
            &loaded,
        );
        self.ts.find_changing_bindings();
        // Which reads of a module `var` or uninitialized `let` find it
        // assigned: one walk of the program per entry and test file, in the
        // order its modules evaluate.
        smelt_frontend_ts::analyze_program(&typescript_sources, &runs, &loaded, &mut self.ts);
        smelt_frontend_ts::predeclare_program_types(&typescript_sources, &mut self.ts, ts_facts)
            .map_err(|(path, errors)| {
                io::Error::new(io::ErrorKind::InvalidData, format!("{path}:\n{errors:#?}"))
            })?;
        let taken = self
            .ts
            .type_renames
            .values()
            .flat_map(HashMap::values)
            .chain(&self.ts.top_level_type_names)
            .cloned()
            .collect();
        let program_classes = crate::python::read_program_classes(
            &python,
            &self.ts.project_dir,
            &taken,
            &self.left_out,
        );
        Ok(PredeclaredLowering {
            ts: self.ts,
            py: PyLoweringState {
                program_classes,
                ..PyLoweringState::default()
            },
            early,
        })
    }
}

/// Whole-crate inputs every module's frontend lowering reads.
#[derive(Clone, Copy)]
pub(super) struct ModuleInputs<'input> {
    /// Materialized specialization data.
    pub(super) specialization: &'input crate::specialization::PreparedSpecialization,
    /// TypeScript 7 checker facts for the crate's TypeScript sources.
    pub(super) ts_facts: Option<&'input smelt_ts_model::TsTypeFacts>,
    /// The checkers' verdict, which decides how far each source is trusted.
    pub(super) check: &'input crate::type_gate::CheckReport,
}

/// The categorized diagnostics of the TypeScript module at `path`.
fn frontend_diagnostics(
    path: &str,
    source: &str,
    file_id: FileId,
    errors: &[smelt_frontend_ts::SmeltError],
) -> Vec<ManifestDiagnostic> {
    manifest_diagnostics(
        path,
        source,
        errors.iter().map(|e| {
            (
                e.category,
                e.code,
                e.message.clone(),
                (e.span.file == file_id).then_some(e.span.start),
            )
        }),
    )
}

/// The inputs the frontend lowers the module `source` with.
fn frontend_options<'input>(
    source: &'input ManifestSource,
    path: &str,
    inputs: ModuleInputs<'input>,
) -> smelt_frontend_ts::FrontendOptions<'input> {
    smelt_frontend_ts::FrontendOptions {
        specialization: inputs.specialization.typescript(),
        excluded_modules: &source.excluded_imports,
        ts_facts: inputs.ts_facts,
        trust: inputs.check.typescript_trust(path),
    }
}

/// A predeclared lowering context that lowers manifest files one at a time.
pub(super) struct PredeclaredLowering {
    /// TypeScript frontend context; owns the shared HIR crate between files.
    ts: smelt_frontend_ts::HirCtx,
    /// Python cross-file accumulators.
    py: PyLoweringState,
    /// The modules declared early (an import cycle), by the path of the module
    /// that first reads them; see [`Self::declare_early_bindings`].
    early: HashMap<String, Vec<(ManifestSource, FileId)>>,
}

impl PredeclaredLowering {
    /// Declare what an import cycle makes the module at `importer` read from
    /// modules that lower later. Runs right before that module lowers, so the
    /// declarations may name everything lowered by then.
    fn declare_early_bindings(
        &mut self,
        importer: &str,
        inputs: ModuleInputs<'_>,
    ) -> Result<(), Vec<ManifestDiagnostic>> {
        for (source, file_id) in self.early.remove(importer).unwrap_or_default() {
            let path = source.path.display().to_string();
            smelt_frontend_ts::declare_early_bindings(
                &source.source,
                file_id,
                &path,
                &mut self.ts,
                frontend_options(&source, &path, inputs),
            )
            .map_err(|errors| frontend_diagnostics(&path, &source.source, file_id, &errors))?;
        }
        Ok(())
    }

    /// The Python classes whose instances some container keeps.
    pub(super) fn classes_in_containers(&self) -> BTreeSet<String> {
        crate::python::classes_in_containers(&self.py.program_classes)
    }

    /// The HIR crate lowered so far.
    pub(super) const fn krate(&self) -> &smelt_hir::Crate {
        &self.ts.krate
    }

    /// Mutable access to the HIR crate lowered so far.
    pub(super) const fn krate_mut(&mut self) -> &mut smelt_hir::Crate {
        &mut self.ts.krate
    }

    /// The diagnostics of what every module is needed to tell: a Python
    /// function that only runs for the types it is called with, and that no
    /// module calls.
    pub(super) fn whole_program_diagnostics(
        &self,
        sources: &[&ManifestSource],
        file_ids: &[FileId],
    ) -> Vec<ManifestDiagnostic> {
        crate::python::uncalled_definitions(&self.py.program_classes, sources, file_ids)
    }

    /// Finish lowering and hand back the crate.
    pub(super) fn into_crate(mut self) -> smelt_hir::Crate {
        crate::python::finish_attribute_accessors(&mut self.ts.krate);
        self.ts.krate
    }

    /// Lower one manifest file into the shared crate.
    ///
    /// Returns the lowered module or the file's categorized diagnostics; in
    /// both cases the context stays usable, so a recoverable driver can keep
    /// lowering the remaining modules with already-lowered ones resolvable.
    /// The source's language was decided when it was read (a laid typed-version
    /// file can carry TypeScript text under a `.js` path), so the path is not
    /// re-classified.
    pub(super) fn lower_source(
        &mut self,
        source: &ManifestSource,
        file_id: FileId,
        inputs: ModuleInputs<'_>,
    ) -> Result<ModuleId, Vec<ManifestDiagnostic>> {
        let file_string = source.path.display().to_string();
        match source.lang {
            SourceLang::TypeScript | SourceLang::TypeScriptDeclaration => {
                self.declare_early_bindings(&file_string, inputs)?;
                smelt_frontend_ts::to_hir_with_options(
                    &source.source,
                    file_id,
                    &file_string,
                    &mut self.ts,
                    frontend_options(source, &file_string, inputs),
                )
                .map_err(|errors| {
                    frontend_diagnostics(&file_string, &source.source, file_id, &errors)
                })
            }
            SourceLang::Python | SourceLang::PythonDeclaration => {
                // The Python frontend threads the crate by value; it is moved
                // out of the TypeScript context and put back afterwards.
                let (krate, module_namespaces, enum_classes, outcome) =
                    crate::python::lower_manifest_source(
                        std::mem::take(&mut self.ts.krate),
                        std::mem::take(&mut self.py.module_namespaces),
                        std::mem::take(&mut self.py.enum_classes),
                        &self.py.program_classes,
                        &source.source,
                        file_id,
                        &file_string,
                        inputs.specialization.python(),
                        source.is_entry,
                    );
                self.ts.krate = krate;
                self.py.module_namespaces = module_namespaces;
                self.py.enum_classes = enum_classes;
                if let Ok(module) = &outcome {
                    self.publish_python_module(*module, &file_string);
                }
                outcome
            }
        }
    }
}

impl PredeclaredLowering {
    /// Publish the top-level names of the Python module `module`, lowered from
    /// `path`, so a TypeScript import of them binds through that module.
    fn publish_python_module(&mut self, module: ModuleId, path: &str) {
        let krate = &self.ts.krate;
        let Some(lowered) = usize::try_from(module.0)
            .ok()
            .and_then(|index| krate.modules.get(index))
        else {
            return;
        };
        let own = lowered.items.iter().filter_map(|id| {
            let name = match krate.items.get(usize::try_from(id.0).ok()?)? {
                Item::Function(function) => function.name,
                Item::Class(class) => class.name,
                Item::Interface(interface) => interface.name,
                Item::TypeAlias(alias) => alias.name,
                Item::Const(constant) => constant.name,
                Item::MutableGlobal(global) => global.name,
            };
            Some((name, *id))
        });
        // `from .impl import twice` makes `twice` a name of this module too.
        let named = lowered
            .reexports
            .iter()
            .copied()
            .chain(own)
            .filter_map(|(name, id)| {
                // A class that another module has one of the same name with has
                // a new name in the crate.
                let spelling = krate
                    .names
                    .get(name)
                    .or_else(|| krate.symbols.source(name))
                    .or_else(|| krate.symbols.get(name))?;
                Some((spelling.to_owned(), id))
            })
            .collect::<Vec<_>>();
        self.ts.publish_foreign_module(path, named);
    }
}

/// The recoverable (diagnostics-collecting) driver's state between files.
pub(super) enum RecoverableLowering {
    /// Lowering continues; the context is consistent.
    Lowering(Box<PredeclaredLowering>),
    /// A frontend panic unwound through the context mid-file; its crate and
    /// accumulators may be half-updated, so nothing further is lowered or read.
    Poisoned,
}

impl RecoverableLowering {
    /// Start recoverable lowering from a predeclared context.
    pub(super) fn new(lowering: PredeclaredLowering) -> Self {
        Self::Lowering(Box::new(lowering))
    }

    /// Lower one file, catching a frontend panic and poisoning the driver.
    ///
    /// Returns `None` when the driver is poisoned, otherwise the file's lowering
    /// outcome. A poisoned driver never lowers again.
    pub(super) fn lower_source(
        &mut self,
        source: &ManifestSource,
        file_id: FileId,
        inputs: ModuleInputs<'_>,
    ) -> Option<Result<ModuleId, Vec<ManifestDiagnostic>>> {
        let Self::Lowering(lowering) = self else {
            return None;
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            lowering.lower_source(source, file_id, inputs)
        }));
        match outcome {
            Ok(lowered) => Some(lowered),
            Err(_panic) => {
                *self = Self::Poisoned;
                None
            }
        }
    }

    /// The crate lowered so far, unless a panic poisoned it.
    pub(super) const fn krate(&self) -> Option<&smelt_hir::Crate> {
        match self {
            Self::Lowering(lowering) => Some(lowering.krate()),
            Self::Poisoned => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::read_manifest_source;

    /// A laid typed version carries TypeScript under a `.js` path, so language is
    /// the source's and not the path's: its unique symbols are predeclared. A
    /// module ordered before it in an import cycle reads them from here.
    #[test]
    fn a_laid_js_source_predeclares_its_unique_symbols() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let written = directory.path().join("index.ts");
        std::fs::write(
            &written,
            "export const tag: unique symbol = Symbol(\"tag\");\n",
        )?;
        let mut laid = read_manifest_source(written)?;
        laid.path = directory.path().join("index.js");

        let seed = ManifestSeed::scan(&[&laid], &["index".to_owned()], HashSet::new());
        let lowering = SeededLowering::new(seed).predeclare(&[&laid], &[FileId(0)], None)?;
        let path = laid.path.display().to_string();
        let symbols = &lowering.ts.predeclared_unique_symbols;
        let tag = smelt_frontend_ts::QualifiedExport {
            module: ModuleKey::of_path(&path),
            name: "tag".to_owned(),
        };
        if symbols.contains_key(&tag) {
            return Ok(());
        }
        Err(format!("`tag` was not predeclared for {path}: {symbols:?}").into())
    }
}
