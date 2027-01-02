//! Manifest source graph helpers.
//!
//! This module collects import edges from manifest entries and computes
//! dependency-first ordering for multi-file lowering.

use std::{
    borrow::Borrow,
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use smelt_ts_model::AskedBy;

use crate::absent_modules::absent_module;
use crate::{
    published_javascript::{Declarations, Published},
    sound::SoundSettings,
    sound_overlay::{SoundOverlay, TypedVersionOrigin},
    source_files::{SourceLang, exclusion_base, path_matches_glob},
    typescript_resolution::{
        TypeScriptResolver, WorkspacePackage, find_workspace_package, manifest_import_candidates,
        workspace_search_root,
    },
};

/// A manifest source entry prepared for module graph ordering.
#[derive(Debug, Clone)]
pub(crate) struct ManifestSource {
    /// Original manifest entry resolved against the manifest directory.
    pub(crate) path: PathBuf,
    /// Which file this is, however [`Self::path`] spells it: the canonical path,
    /// resolved once when the source is read. Every dependency path is
    /// canonical too, so an edge names the source whose `canonical` it equals.
    /// The path as given for a file only the typed-version layer has.
    pub(crate) canonical: PathBuf,
    /// Whether this source is a program entry (a `[sources] entries` file, or
    /// the file a single-file command names) rather than a module reached only
    /// by import or test discovery. Python runs an entry as `__main__`.
    pub(crate) is_entry: bool,
    /// Whether the manifest's `test-globs` select this source.
    pub(crate) is_test: bool,
    /// Source text read while scanning imports.
    pub(crate) source: String,
    /// Source language inferred from the file extension.
    pub(crate) lang: SourceLang,
    /// Import specifiers found before lowering.
    imports: Vec<ManifestImport>,
    /// Resolved local dependency paths, canonical: every edge the dependency closure follows.
    pub(crate) dependencies: Vec<PathBuf>,
    /// Each import specifier the closure resolved, with the module it names
    /// (the first target; a barrel's re-exported files follow it in
    /// [`Self::dependencies`]).
    ///
    /// The type checkers' module resolution is generated from these edges
    /// (`crate::check_program`), so a module Smelt resolves is one the
    /// checkers resolve, to the same file.
    pub(crate) resolved_imports: Vec<ResolvedImport>,
    /// Each import specifier whose modules `[sources] exclude` pruned, with the
    /// module it names: out of the crate, but still the module the import
    /// means, so the type checker reads its declarations.
    pub(crate) excluded_targets: Vec<ResolvedImport>,
    /// Those modules, as far as they can be read, with what their own imports
    /// name.
    pub(crate) excluded_modules: Vec<Arc<Self>>,
    /// The subset of [`Self::dependencies`] reached through VALUE imports,
    /// which is what the lowering order follows (see [`order_manifest_sources`]).
    pub(crate) value_dependencies: Vec<PathBuf>,
    /// The modules evaluating this one evaluates first, in order: those its
    /// value imports name. A barrel's re-exported files are not among them, as
    /// the barrel itself says which of those it evaluates.
    pub(crate) evaluated_imports: Vec<PathBuf>,
    /// The modules this one evaluates when its code asks for them
    /// (`import("./m")`), each once.
    pub(crate) loaded_imports: Vec<PathBuf>,
    /// The built-in modules its code asks for so (`import("node:path")`).
    pub(crate) loaded_host_modules: Vec<String>,
    /// The specifiers its code asks for that name nothing, for Node neither,
    /// with what Node says of each (`crate::absent_modules`).
    pub(crate) absent_modules: Vec<(String, smelt_frontend_ts::AbsentModule)>,
    /// Import specifiers in this file that resolve wholly to excluded modules.
    ///
    /// `[sources] exclude` prunes the dependency closure, not only the roots
    /// (see [`DependencyCollector::excluded_target`]), so a specifier can name
    /// a module that is deliberately out of scope. The frontend needs the
    /// *specifier as written* to report a useful blocker at the import site,
    /// and it cannot recompute the mapping itself without duplicating the
    /// resolver — so the collector, which already resolved every edge, records
    /// it here.
    pub(crate) excluded_imports: Vec<String>,
    /// Bare package specifiers Smelt resolved to nothing: no file (not
    /// installed, not a `[packages]` source) and no host module Smelt models.
    ///
    /// Lowering reads such an import as a dynamic value, and the type checker
    /// is given the same view: an untyped module (see
    /// `crate::check_program::typescript_program`).
    pub(crate) unresolved_packages: Vec<String>,
    /// The `tsconfig.json` of the project this source belongs to, on the one
    /// source that speaks for the program: the first the manifest names whose
    /// project has one.
    pub(crate) project_config: Option<PathBuf>,
    /// The typed version of a package this source was laid from, if any.
    ///
    /// Set for a file a `sound.json` lays (see [`crate::sound`]): its text is
    /// the laid text, its path the installed package path it takes the place
    /// of. A frontend rejection of such a source is reported as the typed
    /// version's error rather than as a project source's.
    pub(crate) typed_version: Option<Arc<TypedVersionOrigin>>,
    /// For a package's published JavaScript, where its types are declared: it is read as
    /// the module they describe (`smelt_frontend_ts::published_module_text`). What
    /// the checker says of the inside of one is not the program's to fix.
    pub(crate) published: Option<Declarations>,
}

impl ManifestSource {
    /// Whether this file imports `specifier` and finds what it names, the types of
    /// it at least.
    pub(crate) fn finds(&self, specifier: &str) -> bool {
        self.imports.iter().any(|import| import.module == specifier)
            && !self
                .unresolved_packages
                .iter()
                .any(|package| package == specifier)
    }

    /// The directory the absolute imports of this Python file start from, when
    /// one of them names a file of the project: its own, as Python has it for
    /// the script it runs.
    pub(crate) fn python_import_root(&self) -> Option<&Path> {
        let is_absolute = |specifier: &str| {
            let mut spelled = self
                .imports
                .iter()
                .filter(|import| import.module == specifier)
                .peekable();
            spelled.peek().is_some() && spelled.all(|import| import.python_relative_level.is_none())
        };
        (self.lang == SourceLang::Python
            && self
                .resolved_imports
                .iter()
                .any(|import| is_absolute(&import.specifier)))
        .then(|| self.canonical.parent())
        .flatten()
    }
}

/// One import edge as Smelt resolved it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedImport {
    /// The specifier as written (`./math`, `geom`, `utility/sub`).
    pub(crate) specifier: String,
    /// What asks for the module.
    pub(crate) by: AskedBy,
    /// The canonical path of the module it names.
    pub(crate) target: PathBuf,
}

/// Import metadata found while scanning source text.
#[derive(Debug, Clone)]
pub(crate) struct ManifestImport {
    /// Module specifier as written in source.
    pub(crate) module: String,
    /// Named value imports, when the statement exposes them cheaply.
    pub(crate) names: Option<Vec<String>>,
    /// Python relative import level from `from .pkg import name` syntax.
    pub(crate) python_relative_level: Option<u32>,
    /// Whether the statement is TypeScript `import type` / `export type .. from`,
    /// which is erased and imports no value.
    pub(crate) type_only: bool,
    /// Whether the module is evaluated when code asks for it
    /// (`smelt_frontend_ts::ModuleRequest::on_demand`).
    pub(crate) on_demand: bool,
    /// How a package is asked which file it is.
    pub(crate) by: AskedBy,
}

impl ManifestImport {
    /// This import, which names the module at `target`.
    fn resolved_to(&self, target: PathBuf) -> ResolvedImport {
        ResolvedImport {
            specifier: self.module.clone(),
            by: self.by,
            target,
        }
    }
}

/// DFS colour of a manifest source in [`ManifestGraphVisit::marks`].
///
/// A source with no entry has not been reached yet (white).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// On the current DFS stack (grey): reaching it again is a back edge.
    InProgress,
    /// Emitted with all its reachable dependencies (black).
    Done,
}

/// Mutable state while visiting the manifest import graph.
struct ManifestGraphVisit<'a> {
    /// Manifest sources being ordered.
    sources: &'a [ManifestSource],
    /// The position of each source, by canonical path.
    index: &'a HashMap<&'a Path, usize>,
    /// Dependency-first output order.
    ordered: Vec<usize>,
    /// DFS colour of every source reached so far.
    marks: HashMap<usize, Mark>,
}

/// Reads a manifest entry and collects imports for dependency sorting.
pub(crate) fn read_manifest_source(
    path: PathBuf,
) -> Result<ManifestSource, Box<dyn std::error::Error>> {
    let lang = SourceLang::from_path(&path.display().to_string())?;
    let source = fs::read_to_string(&path)?;
    scanned_source(path, source, lang, None)
}

/// Reads a collected dependency, through the typed-version layer.
///
/// A laid file is read from the layer and is always TypeScript (or a
/// TypeScript declaration file): in format 2 a laid `.js` holds TypeScript
/// text, and Smelt's only JavaScript-capable frontend is the TypeScript one
/// (see [`crate::sound`]). Any other path is read from disk as before.
fn read_collected_source(
    path: PathBuf,
    overlay: &SoundOverlay,
    declared: Option<Declarations>,
) -> Result<ManifestSource, Box<dyn std::error::Error>> {
    let Some((source, origin)) = overlay.laid(&path) else {
        if crate::json_modules::is_json(&path) {
            let source = crate::json_modules::module_text(&fs::read_to_string(&path)?);
            return scanned_source(path, source, SourceLang::TypeScript, None);
        }
        if let Some(declarations) = declared {
            let source = declarations.module_text(&path)?;
            let mut module = scanned_source(path, source, SourceLang::TypeScript, None)?;
            module.published = Some(declarations);
            return Ok(module);
        }
        return read_manifest_source(path);
    };
    let lang = match SourceLang::from_path(&path.display().to_string()) {
        Ok(SourceLang::TypeScriptDeclaration) => SourceLang::TypeScriptDeclaration,
        _ => SourceLang::TypeScript,
    };
    scanned_source(path, source, lang, Some(origin))
}

/// The source at `path` with the text `source`, its imports scanned and none
/// of them resolved yet.
fn scanned_source(
    path: PathBuf,
    source: String,
    lang: SourceLang,
    typed_version: Option<Arc<TypedVersionOrigin>>,
) -> Result<ManifestSource, Box<dyn std::error::Error>> {
    let imports = scan_imports(&source, lang).map_err(|message| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("failed to scan imports in {}: {message}", path.display()),
        )
    })?;
    Ok(ManifestSource {
        canonical: canonical_path(&path),
        path,
        is_entry: false,
        is_test: false,
        source,
        lang,
        imports,
        dependencies: Vec::new(),
        resolved_imports: Vec::new(),
        excluded_targets: Vec::new(),
        excluded_modules: Vec::new(),
        value_dependencies: Vec::new(),
        evaluated_imports: Vec::new(),
        loaded_imports: Vec::new(),
        loaded_host_modules: Vec::new(),
        absent_modules: Vec::new(),
        project_config: None,
        excluded_imports: Vec::new(),
        unresolved_packages: Vec::new(),
        typed_version,
        published: None,
    })
}

/// `path` canonicalized when it exists, so every spelling that reaches one file
/// agrees: an entry joined onto a relative manifest directory (`src/types.ts`),
/// an import resolved to an absolute path, a path through a symlinked
/// directory. Kept apart, the file was lowered once per spelling with its own
/// copy of every type.
pub(crate) fn canonical_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Expands root manifest entries with local imports discovered from each source.
///
/// `excludes` are the `[sources] exclude` globs, matched against each resolved
/// dependency relative to `manifest_dir`. An excluded module is pruned from the
/// closure rather than only from the root set: a module reached transitively is
/// exactly the case root filtering cannot express, and it is the common one —
/// a barrel re-export or one value import is enough to drag a whole
/// out-of-scope surface into the crate.
///
/// `packages` are the resolved `[packages.<name>]` declarations: a bare import
/// of a declared package resolves into its source tree before any workspace
/// `package.json` is consulted, and each package's own excludes prune the
/// closure the same way.
///
/// `sound` enables typed versions of packages (see [`crate::sound`]); `None`
/// resolves every package as installed, which single-file commands use.
pub(crate) fn dependency_closure(
    roots: Vec<ManifestSource>,
    excludes: &[String],
    manifest_dir: &Path,
    packages: &[crate::package_sources::ResolvedPackage],
    sound: Option<SoundSettings>,
) -> Result<Vec<ManifestSource>, Box<dyn std::error::Error>> {
    let mut collector =
        DependencyCollector::new(excludes.to_vec(), manifest_dir, packages.to_vec(), sound);
    // The first root whose project has a configuration speaks for the program.
    let configured = roots
        .iter()
        .filter(|root| root.lang.is_typescript())
        .find_map(|root| {
            let config = collector.ts_resolver.project_config(&root.canonical)?;
            Some((root.canonical.clone(), config))
        });
    if let Some((_, config)) = &configured {
        collector.ts_resolver.follow(config);
    }
    for root in roots {
        collector.collect_source(root)?;
    }
    crate::published_javascript::keep_reached(&mut collector.sources);
    crate::published_javascript::report_undeclared(&collector.sources);
    if let Some((root, config)) = configured
        && let Some(source) = collector
            .sources
            .iter_mut()
            .find(|source| source.canonical == root)
    {
        source.project_config = Some(config);
    }
    collector
        .sources
        .extend(decorator_contexts(&collector.sources)?);
    Ok(collector.sources)
}

/// The library's declarations of the contexts decorators get, as a source of the
/// program, when one of `sources` uses one: they are plain object types, which
/// lower as the program's own do.
fn decorator_contexts(
    sources: &[ManifestSource],
) -> Result<Option<ManifestSource>, Box<dyn std::error::Error>> {
    let named = sources.iter().any(|source| {
        source.lang.is_typescript()
            && smelt_frontend_ts::names_decorator_context(
                &source.source,
                &source.path.display().to_string(),
            )
    });
    named
        .then(smelt_ts_types::decorator_declarations)
        .flatten()
        .map(|(path, text)| {
            let lang = SourceLang::TypeScriptDeclaration;
            scanned_source(PathBuf::from(path), text.to_owned(), lang, None)
        })
        .transpose()
}

/// Returns manifest source indexes in dependency-first order.
///
/// The order follows VALUE imports only. A TypeScript `import type` (or
/// `export type .. from`) is erased: it imports no binding and does not take
/// part in ES module evaluation order, so it must not order lowering either.
/// Following it let a type-only cycle decide which side lowers first: in Hono
/// `context.ts -> types.ts (type-only) -> hono-base.ts`, the walk could enter
/// `compose.ts` through a type-only edge, cut the cycle there, and lower
/// `hono-base.ts`, which imports the VALUE `compose`, before it, so the call
/// bound an unresolved, erased import. Types do not depend on this order:
/// declarations are predeclared crate-wide before any module lowers.
///
/// Import cycles are legal in both TypeScript and Python, so ordering cannot
/// fail: a value-import cycle is CUT at the back edge the DFS meets, and the
/// module that closes the cycle lowers before the one that opened it. This is
/// deliberate and matches ES module evaluation, which also starts the cycle's
/// first-visited module last; lowering reports any cycle shape whose runtime
/// symbols cannot be resolved in that order. Every source is emitted exactly
/// once, in a stable order.
pub(crate) fn order_manifest_sources(sources: &[ManifestSource]) -> Vec<usize> {
    let index = source_index(sources);
    let mut visit = ManifestGraphVisit {
        sources,
        index: &index,
        ordered: Vec::new(),
        marks: HashMap::new(),
    };

    for idx in 0..sources.len() {
        visit_manifest_source(idx, &mut visit);
    }

    visit.ordered
}

/// Each source's position in `sources`, by [`ManifestSource::canonical`], which
/// is what a dependency path equals.
pub(crate) fn source_index<S: Borrow<ManifestSource>>(sources: &[S]) -> HashMap<&Path, usize> {
    sources
        .iter()
        .enumerate()
        .map(|(position, source)| (source.borrow().canonical.as_path(), position))
        .collect()
}

/// Stateful dependency collector for one manifest expansion.
struct DependencyCollector {
    /// Sources discovered so far in traversal order.
    sources: Vec<ManifestSource>,
    /// The excluded modules read so far, by canonical path; `None` for one that
    /// cannot be read.
    excluded: HashMap<PathBuf, Option<Arc<ManifestSource>>>,
    /// Canonical paths of the sources that have already been collected.
    seen: HashSet<PathBuf>,
    /// TypeScript resolver reused across all import edges.
    ts_resolver: TypeScriptResolver,
    /// The typed-version layer `ts_resolver` reads through.
    overlay: SoundOverlay,
    /// Parsed TypeScript barrel export maps keyed by canonical path.
    barrel_exports: HashMap<PathBuf, HashMap<String, String>>,
    /// The packages looked for so far, by the root of the workspace and their
    /// name.
    workspace_packages: HashMap<(PathBuf, String), Option<WorkspacePackage>>,
    /// `[sources] exclude` globs applied to every resolved dependency.
    excludes: Vec<String>,
    /// The directory the exclude globs are relative to: the manifest's, through
    /// [`exclusion_base`]. The paths it is stripped from are canonical, so a
    /// base that is not would make the strip a no-op and silently disable
    /// every exclude.
    exclusion_base: PathBuf,
    /// `[packages.<name>]` source trees, consulted before workspace packages.
    packages: Vec<crate::package_sources::ResolvedPackage>,
    /// The published JavaScript found so far.
    published: Published,
}

impl DependencyCollector {
    /// Creates an empty collector that prunes `excludes` from the closure and
    /// resolves bare specifiers through `packages` first.
    fn new(
        excludes: Vec<String>,
        manifest_dir: &Path,
        packages: Vec<crate::package_sources::ResolvedPackage>,
        sound: Option<SoundSettings>,
    ) -> Self {
        let overlay = SoundOverlay::with_settings(sound);
        Self {
            sources: Vec::new(),
            excluded: HashMap::new(),
            seen: HashSet::new(),
            ts_resolver: TypeScriptResolver::new(overlay.clone()),
            overlay,
            barrel_exports: HashMap::new(),
            workspace_packages: HashMap::new(),
            excludes,
            exclusion_base: exclusion_base(manifest_dir),
            packages,
            published: Published::default(),
        }
    }

    /// Returns whether a resolved dependency path is excluded by the manifest.
    ///
    /// Resolved paths and [`Self::exclusion_base`] are canonical, so the exclude
    /// globs — which are written
    /// relative to the manifest directory — are matched against the path the
    /// manifest's author wrote. A manifest reached through a symlink, or named
    /// without a directory component so that its parent is `""`, both used to
    /// leave the dependency path ABSOLUTE after the prefix strip, which no
    /// manifest-relative glob can match.
    fn excluded_target(&self, path: &Path) -> bool {
        if self
            .packages
            .iter()
            .any(|package| package.excludes_path(path))
        {
            return true;
        }
        if self.excludes.is_empty() {
            return false;
        }
        let relative = path.strip_prefix(&self.exclusion_base).unwrap_or(path);
        self.excludes
            .iter()
            .any(|pattern| path_matches_glob(relative, pattern))
    }
}

impl DependencyCollector {
    /// The excluded module at `path`, with what its own imports name: the type
    /// checker reads it as it reads a source. `None` when it is no TypeScript or
    /// cannot be read.
    fn excluded_module(&mut self, path: &Path) -> Option<Arc<ManifestSource>> {
        if let Some(read) = self.excluded.get(path) {
            return read.clone();
        }
        let declared = self.published.declarations(path);
        let module = read_collected_source(path.to_path_buf(), &self.overlay, declared)
            .ok()
            .filter(|module| module.lang.is_typescript())
            .map(|mut module| {
                for import in &module.imports {
                    let targets = self.resolve_import_to_existing_sources(&module, import);
                    if let Some(target) = targets.ok().and_then(|found| found.into_iter().next()) {
                        module.resolved_imports.push(import.resolved_to(target));
                    } else if is_missing_package(&module, &import.module) {
                        module.unresolved_packages.push(import.module.clone());
                    }
                }
                Arc::new(module)
            });
        self.excluded.insert(path.to_path_buf(), module.clone());
        module
    }

    /// Adds one source and recursively adds local import targets that exist on disk.
    ///
    /// Each import edge is resolved and then filtered against the manifest's
    /// `[sources] exclude` globs. A specifier whose targets are *all* excluded
    /// is recorded in `excluded_imports` so the frontend can name the manifest
    /// exclusion when a value imported from it is used; a specifier with a mix
    /// of excluded and included targets keeps its included targets and is not
    /// recorded, because at that point the exclusion is a property of
    /// individual names rather than of the module, and a name that came from a
    /// pruned file takes the ordinary unresolved-identifier path.
    fn collect_source(
        &mut self,
        mut source: ManifestSource,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if !self.seen.insert(source.canonical.clone()) {
            return Ok(());
        }
        let mut dependencies = Vec::new();
        let mut resolved_imports = Vec::new();
        let mut excluded_targets = Vec::new();
        let mut excluded_modules = Vec::new();
        let mut value_dependencies = Vec::new();
        let mut evaluated_imports = Vec::new();
        let mut loaded_imports = Vec::new();
        let mut excluded_imports = Vec::new();
        let mut unresolved_packages = Vec::new();
        let mut loaded_host_modules = Vec::new();
        let mut absent_modules = Vec::new();
        for import in &source.imports {
            let resolved = self.resolve_import_to_existing_sources(&source, import)?;

            let (included, excluded): (Vec<PathBuf>, Vec<PathBuf>) = resolved
                .into_iter()
                .partition(|path| !self.excluded_target(path));
            if !excluded.is_empty()
                && included.is_empty()
                && !excluded_imports.contains(&import.module)
            {
                excluded_imports.push(import.module.clone());
            }
            if !import.type_only {
                value_dependencies.extend(included.iter().cloned());
                let evaluated = if import.on_demand {
                    &mut loaded_imports
                } else {
                    &mut evaluated_imports
                };
                evaluated.extend(included.first().cloned());
            }
            if let Some(target) = included.first() {
                resolved_imports.push(import.resolved_to(target.clone()));
            } else if let Some(target) = excluded.first() {
                excluded_targets.push(import.resolved_to(target.clone()));
                excluded_modules.extend(self.excluded_module(target));
            } else if is_missing_package(&source, &import.module)
                && !unresolved_packages.contains(&import.module)
            {
                unresolved_packages.push(import.module.clone());
            }
            if import.on_demand && included.is_empty() && excluded.is_empty() {
                if smelt_stdlib::is_host_module(&import.module) {
                    loaded_host_modules.push(import.module.clone());
                } else if let Some(absent) =
                    absent_module(&source.canonical, &self.exclusion_base, &import.module)
                {
                    absent_modules.push((import.module.clone(), absent));
                }
            }
            dependencies.extend(included);
        }
        source.dependencies.clone_from(&dependencies);
        source.resolved_imports = resolved_imports;
        source.excluded_targets = excluded_targets;
        source.excluded_modules = excluded_modules;
        source.value_dependencies = value_dependencies;
        source.evaluated_imports = evaluated_imports;
        source.loaded_imports = loaded_imports;
        source.loaded_host_modules = loaded_host_modules;
        source.absent_modules = absent_modules;
        source.excluded_imports = excluded_imports;
        source.unresolved_packages = unresolved_packages;
        self.sources.push(source);
        for path in dependencies {
            if self.seen.contains(&path) {
                continue;
            }
            let declared = self.published.declarations(&path);
            let dep = read_collected_source(path, &self.overlay, declared)?;
            self.collect_source(dep)?;
        }
        Ok(())
    }

    /// Resolves a local import specifier to existing source files.
    fn resolve_import_to_existing_sources(
        &mut self,
        importer: &ManifestSource,
        import: &ManifestImport,
    ) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
        if importer.lang.is_typescript() {
            return self.resolve_typescript_import_to_existing_sources(importer, import);
        }

        // `import math` is the interpreter's `math`, whatever the project holds.
        if import.python_relative_level.is_none()
            && crate::python::is_unshadowable_module(&import.module)
        {
            return Ok(Vec::new());
        }
        let base = python_import_base(&importer.path, import);
        for candidate in manifest_import_candidates(&base) {
            if candidate.is_file() {
                return Ok(vec![stub_source(&candidate).canonicalize()?]);
            }
        }
        Ok(Vec::new())
    }

    /// Resolves a TypeScript import specifier with the shared resolver.
    fn resolve_typescript_import_to_existing_sources(
        &mut self,
        importer: &ManifestSource,
        import: &ManifestImport,
    ) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
        // A bare specifier's package gets its typed version looked up (and
        // laid, when it fits) before the resolver reads anything inside it.
        self.overlay.activate(&importer.path, &import.module);
        let Some(candidate) =
            self.ts_resolver
                .resolve(&importer.canonical, &import.module, import.by)
        else {
            if let Some(file) = self.ts_resolver.declared_module(importer, import) {
                return Ok(vec![self.published.note_types(file)]);
            }
            return self.resolve_workspace_package_import(&importer.path, import);
        };
        let source_candidate = stub_source(&candidate);
        let canonical_candidate = self.overlay.canonical_path(&source_candidate)?;
        self.published.note(&canonical_candidate, || {
            self.ts_resolver
                .declarations(importer, import, &canonical_candidate)
        });
        if let Some(mut targets) =
            self.resolve_barrel_import_targets(&source_candidate, &canonical_candidate, import)
        {
            prepend_unique_dependency(&mut targets, canonical_candidate);
            return Ok(targets);
        }
        Ok(vec![canonical_candidate])
    }

    /// Resolve a bare package import through workspace package metadata.
    fn resolve_workspace_package_import(
        &mut self,
        importer_path: &Path,
        import: &ManifestImport,
    ) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
        if import.module.starts_with('.') || import.module.starts_with('/') {
            return Ok(Vec::new());
        }
        let package_name = crate::sound::bare_package_name(&import.module);
        if let Some(package) = self
            .packages
            .iter()
            .find(|package| package.name == package_name)
            && let Some(base) = package.module_base(&import.module)
        {
            return self.resolve_declared_package_module(&base, import);
        }
        let looked_for = (workspace_search_root(importer_path), package_name);
        if !self.workspace_packages.contains_key(&looked_for) {
            let target = find_workspace_package(&looked_for.0, &looked_for.1)?;
            self.workspace_packages.insert(looked_for.clone(), target);
        }
        let Some(entry) = self
            .workspace_packages
            .get(&looked_for)
            .and_then(Option::as_ref)
            .and_then(|package| {
                self.ts_resolver
                    .resolve_in_workspace(package, &import.module, import.by)
            })
        else {
            return Ok(Vec::new());
        };
        let workspace_import = ManifestImport {
            module: entry.display().to_string(),
            names: import.names.clone(),
            python_relative_level: None,
            type_only: false,
            on_demand: false,
            by: AskedBy::Import,
        };
        let canonical_entry = entry.canonicalize()?;
        if let Some(mut targets) =
            self.resolve_barrel_import_targets(&entry, &canonical_entry, &workspace_import)
        {
            prepend_unique_dependency(&mut targets, canonical_entry);
            return Ok(targets);
        }
        Ok(vec![canonical_entry])
    }

    /// Resolve a module inside a `[packages.<name>]` source tree.
    ///
    /// `base` is the entry or the subpath next to it; the usual extension and
    /// `index.ts` candidates apply, and an `index.ts` barrel resolves its named
    /// imports to their defining files exactly as a workspace package does.
    fn resolve_declared_package_module(
        &mut self,
        base: &Path,
        import: &ManifestImport,
    ) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
        let Some(entry) = manifest_import_candidates(base)
            .into_iter()
            .find(|candidate| {
                candidate.is_file()
                    && SourceLang::from_path(&candidate.display().to_string()).is_ok()
            })
        else {
            return Ok(Vec::new());
        };
        let package_import = ManifestImport {
            module: entry.display().to_string(),
            names: import.names.clone(),
            python_relative_level: None,
            type_only: false,
            on_demand: false,
            by: AskedBy::Import,
        };
        let canonical_entry = entry.canonicalize()?;
        if let Some(mut targets) =
            self.resolve_barrel_import_targets(&entry, &canonical_entry, &package_import)
        {
            prepend_unique_dependency(&mut targets, canonical_entry);
            return Ok(targets);
        }
        Ok(vec![canonical_entry])
    }

    /// Resolves named imports from an `index.ts` barrel, `candidate`, to their
    /// source files. `canonical` is the barrel's canonical path.
    ///
    /// The named targets are returned alongside the barrel, which callers still
    /// prepend to the dependency list. The barrel is kept because renamed
    /// re-exports define the aliases importers use, but its `export *` edges
    /// are then followed by the collector and can pull in modules the consumer
    /// does not import by name.
    fn resolve_barrel_import_targets(
        &mut self,
        candidate: &Path,
        canonical: &Path,
        import: &ManifestImport,
    ) -> Option<Vec<PathBuf>> {
        if candidate.file_name().is_none_or(|name| name != "index.ts") {
            return None;
        }
        let names = import.names.as_ref()?;
        if names.is_empty() {
            return None;
        }
        if !self.barrel_exports.contains_key(canonical) {
            let source = self.overlay.read_text(candidate).ok()?;
            self.barrel_exports.insert(
                canonical.to_path_buf(),
                scan_typescript_barrel_exports(&source),
            );
        }
        let export_map = self.barrel_exports.get(canonical)?;
        let mut targets = Vec::new();
        for name in names {
            let module = export_map.get(name)?;
            let target = self
                .ts_resolver
                .resolve(canonical, module, AskedBy::Import)?;
            targets.push(self.overlay.canonical_path(&target).ok()?);
        }
        Some(targets)
    }
}

/// Keeps a barrel module in the dependency graph before its selected targets.
///
/// Named barrel imports are resolved to concrete target modules to avoid pulling
/// in an entire package. The barrel still has to be lowered because renamed
/// re-exports, such as `export { enUS as defaultLocale }`, define the public
/// alias that importers reference.
fn prepend_unique_dependency(dependencies: &mut Vec<PathBuf>, dependency: PathBuf) {
    if !dependencies.contains(&dependency) {
        dependencies.insert(0, dependency);
    }
}

/// Builds the filesystem base path for a Python import using AST relative levels.
fn python_import_base(importer_path: &Path, import: &ManifestImport) -> PathBuf {
    let importer_dir = importer_path.parent().unwrap_or_else(|| Path::new("."));
    let base_dir = import.python_relative_level.map_or_else(
        || importer_dir.to_path_buf(),
        |level| python_relative_base_dir(importer_dir, level),
    );
    if import.module.is_empty() {
        base_dir
    } else {
        base_dir.join(import.module.replace('.', "/"))
    }
}

/// Moves from an importer directory to the package root implied by leading dots.
fn python_relative_base_dir(importer_dir: &Path, level: u32) -> PathBuf {
    let mut base = importer_dir.to_path_buf();
    for _ in 1..level {
        if let Some(parent) = base.parent() {
            base = parent.to_path_buf();
        }
    }
    base
}

/// Visits a manifest source and all known local dependencies.
///
/// A dependency already [`Mark::InProgress`] is a back edge of an import cycle
/// and is deliberately not followed (see [`order_manifest_sources`]).
fn visit_manifest_source(idx: usize, visit: &mut ManifestGraphVisit<'_>) {
    // `Done`: already emitted. `InProgress`: a back edge, cut here on purpose.
    if let Some(Mark::Done | Mark::InProgress) = visit.marks.get(&idx) {
        return;
    }
    let Some(source) = visit.sources.get(idx) else {
        return;
    };
    visit.marks.insert(idx, Mark::InProgress);
    for dependency in &source.value_dependencies {
        if let Some(dep) = visit.index.get(dependency.as_path()).copied()
            && dep != idx
        {
            visit_manifest_source(dep, visit);
        }
    }
    visit.marks.insert(idx, Mark::Done);
    visit.ordered.push(idx);
}

/// The module a path names: itself, unless it is a declaration stub Smelt
/// generated (`foo.d.ts` / `foo.pyi` written beside `foo.py` / `foo.ts` for
/// editors), which stands for the source it was generated from.
///
/// `smelt build` writes those stubs into the source tree; an import resolver
/// prefers a `.d.ts` to a `.py` (and a `.pyi` to a `.ts` for Python), so
/// without this the second build of a cross-language project would resolve
/// the import to the stub and lower nothing for the module it projects.
fn stub_source(path: &Path) -> PathBuf {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return path.to_path_buf();
    };
    let (stem, header) = if let Some(stem) = name.strip_suffix(".d.ts") {
        (stem, smelt_hir::TS_STUB_HEADER)
    } else if let Some(stem) = name.strip_suffix(".pyi") {
        (stem, smelt_hir::PY_STUB_HEADER)
    } else {
        return path.to_path_buf();
    };
    if !fs::read_to_string(path).is_ok_and(|text| text.starts_with(header)) {
        return path.to_path_buf();
    }
    ["ts", "tsx", "mts", "cts", "py"]
        .iter()
        .map(|extension| path.with_file_name(format!("{stem}.{extension}")))
        .find(|source| source.is_file())
        .unwrap_or_else(|| path.to_path_buf())
}

/// Maps each name a TypeScript barrel file exports from another module to that
/// module's specifier.
fn scan_typescript_barrel_exports(source: &str) -> HashMap<String, String> {
    smelt_frontend_ts::scan_re_exports(source)
        .into_iter()
        .filter_map(|export| {
            let name = export
                .name
                .or_else(|| barrel_export_name_from_module(&export.specifier))?;
            Some((name, export.specifier))
        })
        .collect()
}

/// Infers a conventional exported symbol from one-module `export *` entries.
///
/// Utility packages commonly expose `flat` with `export * from "./flat"` and
/// place that public function in `flat.ts`. Resolving an imported name equal
/// to the module basename lets a named consumer compile only the modules it
/// actually imports. Multi-export modules still fall back to barrel lowering
/// when their requested name cannot be inferred here.
fn barrel_export_name_from_module(module: &str) -> Option<String> {
    let trimmed = module.strip_prefix("./").unwrap_or(module);
    let mut parts = trimmed.split('/');
    let name = parts.next()?;
    match parts.next() {
        None => Path::new(name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(ToOwned::to_owned),
        Some("index" | "index.ts") => Some(name.to_owned()),
        Some(_) => None,
    }
}

/// Scans TypeScript and Python source text for import module specifiers.
fn scan_imports(source: &str, lang: SourceLang) -> Result<Vec<ManifestImport>, String> {
    match lang {
        SourceLang::TypeScript | SourceLang::TypeScriptDeclaration => Ok(scan_typescript_imports(
            source,
            lang == SourceLang::TypeScriptDeclaration,
        )),
        SourceLang::Python | SourceLang::PythonDeclaration => crate::python::scan_imports(source),
    }
}

/// The modules a TypeScript source imports and exports again; `declaration` says
/// whether it is a declaration file.
fn scan_typescript_imports(source: &str, declaration: bool) -> Vec<ManifestImport> {
    smelt_frontend_ts::scan_module_requests(source, declaration)
        .into_iter()
        .map(|request| ManifestImport {
            module: request.specifier,
            names: request.names,
            python_relative_level: None,
            type_only: request.type_only,
            on_demand: request.on_demand,
            by: request.by,
        })
        .collect()
}

/// Whether `specifier` names a package (`fast-check`, `@scope/pkg/sub`), not a
/// path (`./a`, `/abs`) or a `node:`/`bun:` builtin.
fn is_bare_package_specifier(specifier: &str) -> bool {
    !specifier.is_empty()
        && !specifier.starts_with('.')
        && !specifier.starts_with('/')
        && !specifier.contains(':')
}

/// Whether `specifier`, which names no source in `importer`, is a package that is
/// not there at all.
fn is_missing_package(importer: &ManifestSource, specifier: &str) -> bool {
    importer.lang.is_typescript()
        && is_bare_package_specifier(specifier)
        && !smelt_stdlib::is_host_module(specifier)
        && !is_installed_package(&importer.path, specifier)
}

/// What of the `@types` scope declares the module `specifier`, which names a package or a
/// path in it: `@types/scope__pkg/sub` for `@scope/pkg/sub`.
pub(crate) fn types_package(specifier: &str) -> Option<String> {
    let package = crate::sound::bare_package_name(specifier);
    let inside = specifier.strip_prefix(&package)?;
    let name = package.trim_start_matches('@').replacen('/', "__", 1);
    is_bare_package_specifier(specifier).then(|| format!("@types/{name}{inside}"))
}

/// Whether the package `specifier` names is installed where `importer`
/// resolves packages, itself or as its `@types/` declarations: the type
/// checker then reads its types from disk, whatever Smelt's resolution made
/// of the import (a type-only import of `type-fest`).
fn is_installed_package(importer: &Path, specifier: &str) -> bool {
    let name = crate::sound::bare_package_name(specifier);
    let from = importer.parent().unwrap_or(importer);
    crate::sound::installed_package_dir(from, &name).is_some()
        || types_package(&name)
            .is_some_and(|types| crate::sound::installed_package_dir(from, &types).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn scans_multiline_typescript_imports() {
        let source = r#"
            import { expect, test } from "vitest";
            import {
              ALL_TYPES_DATA_PROVIDER,
              TYPES_DATA_PROVIDER,
            } from "../test/typesDataProvider";
        "#;

        let imports = scan_typescript_imports(source, false);

        assert!(imports.iter().any(|import| {
            import.module == "../test/typesDataProvider"
                && import.names.as_ref().is_some_and(|names| {
                    names
                        == &vec![
                            "ALL_TYPES_DATA_PROVIDER".to_owned(),
                            "TYPES_DATA_PROVIDER".to_owned(),
                        ]
                })
        }));
    }

    /// A semicolon-free multi-line import must not swallow later imports.
    ///
    /// Regression: the scanner only closed a buffered statement on `;`, so in a
    /// source formatted without semicolons (Hono, and Prettier's `semi: false`
    /// generally) the first multi-line import consumed the rest of the file.
    /// Every module imported after it was missing from the dependency closure,
    /// which is invisible until a type imported from one of them silently
    /// erases.
    #[test]
    fn a_multiline_import_without_semicolons_does_not_swallow_later_imports() {
        let source = "import { HonoRequest } from './request'\n\
                      import type {\n\
                        Env,\n\
                        Input,\n\
                      } from './types'\n\
                      import type { ResponseHeader } from './utils/headers'\n\
                      import type { BaseMime } from './utils/mime'\n";

        let modules = scan_typescript_imports(source, false)
            .into_iter()
            .map(|import| import.module)
            .collect::<Vec<_>>();

        assert_eq!(
            modules,
            vec![
                "./request".to_owned(),
                "./types".to_owned(),
                "./utils/headers".to_owned(),
                "./utils/mime".to_owned(),
            ],
            "every import after the multi-line one has to be scanned"
        );
    }

    /// A multi-line `export { .. } from` names its module on the closing line.
    ///
    /// Regression: the scanner only started an export statement on a line that
    /// already contained ` from `, so the Prettier-formatted radash barrel
    /// (`export {\n  debounce,\n  ..\n} from './curry'`) had no dependency edges
    /// at all. The barrel then lowered before the modules it re-exports, and a
    /// test's `import * as _ from '..'` resolved `_.debounce(..)` to an erased
    /// `undefined`. A multi-line local export list (no `from`) is not an edge and
    /// must not swallow the statements after it.
    #[test]
    fn a_multiline_reexport_is_a_dependency_edge() {
        let source = "export {\n\
                        alphabetical,\n\
                        boil\n\
                      } from './array'\n\
                      export type {\n\
                        AggregateError\n\
                      } from './async'\n\
                      const a = 1\n\
                      export {\n\
                        a\n\
                      }\n\
                      export { debounce } from './curry'\n\
                      import {\n\
                        x\n\
                      } from './x'\n";

        let imports = scan_typescript_imports(source, false);
        let modules = imports
            .iter()
            .map(|import| (import.module.as_str(), import.type_only))
            .collect::<Vec<_>>();

        assert_eq!(
            modules,
            vec![
                ("./array", false),
                ("./async", true),
                ("./curry", false),
                ("./x", false)
            ],
            "multi-line re-exports are edges; a local export list is not and swallows nothing"
        );
    }

    /// A value-import cycle is cut, not rejected: every module is emitted once
    /// and the module that closes the cycle lowers first.
    #[test]
    fn value_import_cycles_are_cut_at_the_back_edge() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("smelt_manifest_cycle_{unique}"));
        fs::create_dir_all(&root).expect("create cycle dir");
        let first = root.join("a.ts");
        let second = root.join("b.ts");
        let third = root.join("c.ts");
        fs::write(
            &first,
            "import { b } from './b';\nexport const a = 1;\nb;\n",
        )
        .expect("write a");
        fs::write(
            &second,
            "import { c } from './c';\nexport const b = 2;\nc;\n",
        )
        .expect("write b");
        fs::write(
            &third,
            "import { a } from './a';\nexport const c = 3;\na;\n",
        )
        .expect("write c");

        let roots = vec![read_manifest_source(first.clone()).expect("read a")];
        let sources =
            dependency_closure(roots, &[], Path::new("."), &[], None).expect("collect closure");
        let ordered = order_manifest_sources(&sources)
            .into_iter()
            .map(|index| sources[index].canonical.clone())
            .collect::<Vec<_>>();
        fs::remove_dir_all(&root).expect("remove cycle dir");

        assert_eq!(
            ordered,
            vec![
                canonical_path(&third),
                canonical_path(&second),
                canonical_path(&first)
            ],
            "a -> b -> c -> a is cut at c -> a, so c lowers first and each module once"
        );
    }

    #[test]
    fn orders_relative_typescript_dependencies_before_importers() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("smelt_manifest_test_{unique}"));
        let src_dir = root.join("packages/remeda/src");
        let test_dir = root.join("packages/remeda/test");
        fs::create_dir_all(&src_dir).expect("create src test dir");
        fs::create_dir_all(&test_dir).expect("create helper test dir");
        let importer = src_dir.join("isDefined.test.ts");
        let helper = test_dir.join("typesDataProvider.ts");
        fs::write(
            &importer,
            r#"
                import {
                  ALL_TYPES_DATA_PROVIDER,
                  TYPES_DATA_PROVIDER,
                } from "../test/typesDataProvider";
                export const value = ALL_TYPES_DATA_PROVIDER;
            "#,
        )
        .expect("write importer");
        fs::write(&helper, "export const ALL_TYPES_DATA_PROVIDER = [];\n").expect("write helper");

        let roots = vec![read_manifest_source(importer.clone()).expect("read importer")];
        let sources =
            dependency_closure(roots, &[], Path::new("."), &[], None).expect("collect closure");
        let ordered = order_manifest_sources(&sources);
        let ordered_paths = ordered
            .into_iter()
            .map(|index| sources[index].path.clone())
            .collect::<Vec<_>>();

        assert!(
            ordered_paths
                .iter()
                .position(|path| canonical_path(path) == canonical_path(&helper))
                < ordered_paths
                    .iter()
                    .position(|path| canonical_path(path) == canonical_path(&importer))
        );

        drop(fs::remove_dir_all(root));
    }

    /// A `./x.js` specifier proposes `./x.ts` as a candidate source.
    #[test]
    fn candidates_include_node_next_inputs() {
        let candidates = manifest_import_candidates(Path::new("/tmp/pkg/app.js"));
        assert!(candidates.contains(&PathBuf::from("/tmp/pkg/app.ts")));
        assert!(candidates.contains(&PathBuf::from("/tmp/pkg/app.d.ts")));
    }

    /// A `NodeNext` `./dep.js` import resolves to `dep.ts` in the dependency closure.
    #[test]
    fn collects_node_next_javascript_specifier_dependencies() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("smelt_manifest_nodenext_{unique}"));
        let src_dir = root.join("src");
        fs::create_dir_all(&src_dir).expect("create src test dir");
        let importer = src_dir.join("main.ts");
        let dependency = src_dir.join("app.ts");
        fs::write(
            &importer,
            "import { createApp } from './app.js';\nexport const app = createApp();\n",
        )
        .expect("write importer");
        fs::write(&dependency, "export const createApp = () => 1;\n").expect("write dependency");

        let roots = vec![read_manifest_source(importer).expect("read importer")];
        let sources =
            dependency_closure(roots, &[], Path::new("."), &[], None).expect("collect closure");

        assert!(
            sources
                .iter()
                .any(|source| source.canonical == canonical_path(&dependency)),
            "`./app.js` should resolve to app.ts, got {:?}",
            sources
                .iter()
                .map(|source| source.path.clone())
                .collect::<Vec<_>>()
        );

        drop(fs::remove_dir_all(root));
    }

    /// An excluded module is dropped from the closure and its specifier recorded.
    ///
    /// The importer is a root, so root filtering would keep the dependency:
    /// only closure pruning removes it. The recorded specifier is what lets the
    /// frontend name the exclusion at the import site.
    #[test]
    fn excluded_dependency_is_pruned_and_recorded() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        fs::create_dir_all(root.join("src/client")).expect("create dirs");
        let importer = root.join("src/main.ts");
        fs::write(
            &importer,
            "import { hc } from './client';\nexport const c = hc();\n",
        )
        .expect("write importer");
        fs::write(
            root.join("src/client/index.ts"),
            "export const hc = () => 1;\n",
        )
        .expect("write excluded");

        let roots = vec![read_manifest_source(importer).expect("read importer")];
        let excludes = vec!["src/client/**".to_owned()];
        let sources =
            dependency_closure(roots, &excludes, root, &[], None).expect("collect closure");

        assert_eq!(sources.len(), 1, "excluded module should not be collected");
        assert_eq!(
            sources[0].excluded_imports,
            vec!["./client".to_owned()],
            "the excluded specifier should be recorded as written"
        );
    }

    /// A specifier whose targets are all included records nothing.
    #[test]
    fn included_dependency_is_not_recorded_as_excluded() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        fs::create_dir_all(root.join("src/lib")).expect("create dirs");
        let importer = root.join("src/main.ts");
        fs::write(
            &importer,
            "import { one } from './lib/helper';\nexport const v = one();\n",
        )
        .expect("write importer");
        fs::write(
            root.join("src/lib/helper.ts"),
            "export const one = () => 1;\n",
        )
        .expect("write helper");

        let roots = vec![read_manifest_source(importer).expect("read importer")];
        let excludes = vec!["src/client/**".to_owned()];
        let sources =
            dependency_closure(roots, &excludes, root, &[], None).expect("collect closure");

        assert_eq!(sources.len(), 2, "included dependency should be collected");
        assert!(
            sources
                .iter()
                .all(|source| source.excluded_imports.is_empty()),
            "no specifier should be recorded as excluded"
        );
    }
}
