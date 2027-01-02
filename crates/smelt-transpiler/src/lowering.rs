//! The one lowering driver, for manifests and for single files.
//!
//! [`ManifestLowering`] resolves what a run lowers: the dependency closure, read
//! once, in dependency order, with its module names and file ids. `build`,
//! `check`, `probe`, `dump-hir`, `dump-mir` and every report go through it, so a
//! program lowers the same way whichever command asked. A single file is a
//! project of one entry: it has no manifest, so no excludes, packages, typed
//! versions or specialization, and its target is named `main` as a project's
//! `src/main.ts` is.

use std::{
    borrow::Borrow,
    collections::{BTreeSet, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;
use smelt_codegen_rust::{OpenRecords, PlannedMir};
use smelt_frontend_ts::{DeclaredTypeName, ModuleKey, ScannedTypeNames};
use smelt_hir::endless_params::EndlessParams;
use smelt_hir::{FileId, ModuleId};
use smelt_stdlib::DiagnosticCategory;

use crate::check_program::{CrossLanguageStubs, Language, ModuleGraph};
use crate::config::Config;
use crate::file_sections::FileKind;
use crate::manifest::{
    ManifestSource, canonical_path, dependency_closure, order_manifest_sources,
    read_manifest_source, source_index,
};
use crate::sound::SoundSettings;
use crate::source_files::{
    SourceLang, discover_source_files, discover_test_paths, resolve_manifest_path,
    retain_included_paths,
};
use crate::specialization::PreparedSpecialization;
use crate::timing;
use crate::ts_facts::{Analysis, TsCheck};
use crate::type_gate::{CheckReport, Checked};

mod driver;
mod intake;

pub(crate) use intake::{CheckerTypes, TakenSource};

use driver::{
    ManifestSeed, ModuleInputs, PredeclaredLowering, RecoverableLowering, SeededLowering,
};

/// A lowered crate: its HIR, its modules, and the text each was lowered from.
pub(crate) struct LoweredCrate {
    /// The HIR crate.
    pub(crate) krate: smelt_hir::Crate,
    /// Each lowered module, by its source's display path.
    pub(crate) modules: Vec<(String, ModuleId)>,
    /// The text every source was lowered from.
    pub(crate) sources: LoweredSources,
    /// The MIR of the crate, where [`lower_agreeing`] had to ask it something.
    pub(crate) mir: Option<smelt_mir::Mir>,
}

impl LoweredCrate {
    /// The module lowered from the source at `path`.
    pub(crate) fn module_of(&self, path: &Path) -> Option<ModuleId> {
        let wanted = path.display().to_string();
        self.modules
            .iter()
            .find(|(module_path, _)| *module_path == wanted)
            .map(|(_, module)| *module)
    }
}

/// The text every module of a lowered crate was lowered from, by file id.
///
/// Spans index this text, and nothing else: a file a package's typed version
/// lays over an installed package exists only in memory (see `crate::sound`),
/// and any file may change on disk after it was read. So a span is resolved
/// to a line against this, never by reading the path again; only the lowering
/// that read the sources can build one.
#[derive(Debug, Default)]
pub(crate) struct LoweredSources {
    /// Source text by frontend file id.
    texts: HashMap<FileId, String>,
    /// The sources the manifest's `test-globs` selected.
    tests: HashSet<FileId>,
}

impl LoweredSources {
    /// The texts of `sources`, under the file ids they were lowered with.
    fn of(sources: &[&ManifestSource], file_ids: &[FileId]) -> Self {
        Self {
            texts: file_ids
                .iter()
                .zip(sources)
                .map(|(file_id, source)| (*file_id, source.source.clone()))
                .collect(),
            tests: file_ids
                .iter()
                .zip(sources)
                .filter(|(_, source)| source.is_test)
                .map(|(file_id, _)| *file_id)
                .collect(),
        }
    }

    /// Texts by file id, for a test that lowers nothing.
    #[cfg(test)]
    pub(crate) fn from_texts(texts: impl IntoIterator<Item = (FileId, String)>) -> Self {
        Self {
            texts: texts.into_iter().collect(),
            tests: HashSet::new(),
        }
    }

    /// The text every file was lowered from.
    pub(crate) const fn texts(&self) -> &HashMap<FileId, String> {
        &self.texts
    }

    /// The text the file `file` was lowered from.
    pub(crate) fn text(&self, file: FileId) -> Option<&str> {
        self.texts.get(&file).map(String::as_str)
    }

    /// Whether the file `file` is a library file or a test file.
    pub(crate) fn kind(&self, file: FileId) -> FileKind {
        if self.tests.contains(&file) {
            FileKind::Test
        } else {
            FileKind::Library
        }
    }
}

/// Who runs the definition-time code of a run, once its sources are checked.
#[derive(Clone, Copy)]
enum Specialize<'run> {
    /// No one: each definition only the host could make is reported.
    Never,
    /// The host of a manifest, at this path.
    Manifest(&'run Config, &'run Path),
    /// The same, where code the host cannot run counts as [`Self::Never`].
    Scan(&'run Config, &'run Path),
    /// The host of the program with this entry.
    Program(&'run Path),
}

impl Specialize<'_> {
    /// Runs the code of `sources`, but the class decorators that the checker, by
    /// `facts`, says answer nothing: the program calls those.
    fn run(
        self,
        sources: &[&ManifestSource],
        facts: Option<&smelt_ts_model::TsTypeFacts>,
    ) -> Result<PreparedSpecialization, Box<dyn std::error::Error>> {
        match self {
            Self::Never => Ok(PreparedSpecialization::none()),
            Self::Manifest(config, path) => {
                crate::specialization::prepare(config, path, sources, facts)
            }
            Self::Scan(config, path) => {
                Ok(crate::specialization::prepare(config, path, sources, facts)
                    .unwrap_or_else(|_unrunnable| PreparedSpecialization::none()))
            }
            Self::Program(entry) => crate::specialization::prepare_file(entry, sources, facts),
        }
    }
}

/// One lowering run, resolved and ready; see the module docs.
pub(crate) struct ManifestLowering<'run> {
    /// Every source of the run, in dependency order.
    sources: Vec<ManifestSource>,
    /// Frontend file id of each source.
    file_ids: Vec<FileId>,
    /// Rust-facing module body name of each source.
    module_names: Vec<String>,
    /// Who runs its definition-time code.
    specialize: Specialize<'run>,
    /// Project sources the dependency closure did not reach.
    outside_crate: HashSet<String>,
    /// Whether code that is not TypeScript of this run can import what it exports: a
    /// Python module, or the users of a library.
    is_imported_elsewhere: bool,
    /// Directory paths in erasure records are relative to.
    project_dir: PathBuf,
    /// The source a single-file command prints, by position in `sources`.
    focus: Option<usize>,
    /// Where each source's module body runs at program start, by position in
    /// `sources`; see [`module_run_order`].
    run_order: Vec<Option<u32>>,
}

impl<'run> ManifestLowering<'run> {
    /// Resolves the entries of the manifest at `manifest_path`.
    pub(crate) fn for_manifest(
        config: &'run Config,
        manifest_path: &'run Path,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let specialize = Specialize::Manifest(config, manifest_path);
        Self::resolve(config, manifest_path, specialize)
    }

    /// Like [`Self::for_manifest`], for a caller that only enumerates
    /// blockers: definition-time code the host could not run (a dependency is
    /// not installed, there is no sandbox) leaves its definitions
    /// unspecialized, and lowering reports each as `specialization-required`
    /// beside every other blocker, instead of the run ending with none.
    pub(crate) fn for_blocker_scan(
        config: &'run Config,
        manifest_path: &'run Path,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let specialize = Specialize::Scan(config, manifest_path);
        Self::resolve(config, manifest_path, specialize)
    }

    /// Resolves the manifest's entries, with `specialize` running its
    /// definition-time code.
    fn resolve(
        config: &Config,
        manifest_path: &Path,
        specialize: Specialize<'run>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
        let test_paths = discover_test_paths(config, manifest_dir)?;
        let root_sources = timing::measure("manifest.read_roots", || {
            manifest_root_paths(config, manifest_dir, &test_paths)
                .into_iter()
                .map(read_manifest_source)
                .collect::<Result<Vec<_>, _>>()
        })?;
        let mut sources = timing::measure("manifest.dependency_closure", || {
            let packages = crate::package_sources::resolve_packages(config, manifest_dir)?;
            dependency_closure(
                root_sources,
                config.source_excludes(),
                manifest_dir,
                &packages,
                Some(sound_settings(config, manifest_dir)),
            )
        })?;
        let entry_paths = config
            .entries()
            .iter()
            .map(|path| resolve_manifest_path(manifest_dir, path))
            .collect::<Vec<_>>();
        mark_entries(&mut sources, entry_paths.iter().cloned());
        mark_tests(&mut sources, &test_paths);
        // Ordering cannot fail (import cycles are cut deliberately).
        let Ok(sources) = timing::measure("manifest.order_sources", || {
            Ok::<_, std::convert::Infallible>(in_dependency_order(sources))
        });
        if sources.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "manifest has no source entries to lower",
            )
            .into());
        }
        let ordered = sources.iter().collect::<Vec<_>>();
        let outside_crate = sources_outside_crate(config, manifest_dir, &ordered);
        // The program's entry module is the crate's `main`: its top-level code
        // is what running the program runs, as `for_file` names its target.
        // Named by its file stem, an entry not spelled `main.ts` left
        // `fn main() {}` empty and its body never ran.
        let entry_count = ordered.iter().filter(|source| source.is_entry).count();
        let module_names = manifest_module_names(&ordered, |source| {
            if source.is_entry && entry_count == 1 {
                ENTRY_MODULE_NAME.to_owned()
            } else {
                manifest_module_name(&source.path)
            }
        });
        let run_order = module_run_order(&sources, &entry_paths);
        let file_ids = file_ids(sources.len())?;
        Ok(Self {
            run_order,
            is_imported_elsewhere: config.output_kind() == crate::config::OutputKind::Library
                || python_imports_typescript(&sources),
            sources,
            file_ids,
            module_names,
            specialize,
            outside_crate,
            project_dir: manifest_dir.to_path_buf(),
            focus: None,
        })
    }

    /// Resolves `file` and its local imports.
    ///
    /// Only the target module is reported as lowered, so printed HIR stays on the
    /// requested file, while the crate carries every dependency it references.
    /// No code runs: a definition only the host could make is reported as
    /// `specialization-required`.
    pub(crate) fn for_file(file: &str) -> Result<Self, Box<dyn std::error::Error>> {
        Self::resolve_file(file, Specialize::Never)
    }

    /// [`Self::for_file`], with definition-time code run as a build runs it, so
    /// the crate is the one `smelt build` emits.
    pub(crate) fn for_program(file: &'run str) -> Result<Self, Box<dyn std::error::Error>> {
        Self::resolve_file(file, Specialize::Program(Path::new(file)))
    }

    /// Resolves `file` and its local imports, with `specialize` running its
    /// definition-time code.
    fn resolve_file(
        file: &str,
        specialize: Specialize<'run>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let target = PathBuf::from(file);
        let root = read_manifest_source(target.clone())?;
        let mut closure = dependency_closure(vec![root], &[], Path::new("."), &[], None)?;
        mark_entries(&mut closure, std::iter::once(target.clone()));
        let sources = in_dependency_order(closure);
        let focus = sources.iter().position(|source| source.path == target);
        let ordered = sources.iter().collect::<Vec<_>>();
        let module_names = manifest_module_names(&ordered, |source| {
            if source.path == target {
                ENTRY_MODULE_NAME.to_owned()
            } else {
                manifest_module_name(&source.path)
            }
        });
        let file_ids = file_ids(sources.len())?;
        let run_order = module_run_order(&sources, std::slice::from_ref(&target));
        Ok(Self {
            run_order,
            is_imported_elsewhere: python_imports_typescript(&sources),
            sources,
            file_ids,
            module_names,
            specialize,
            outside_crate: HashSet::new(),
            project_dir: PathBuf::from("."),
            focus,
        })
    }

    /// Type-checks every source of the run: the TypeScript checker over the
    /// TypeScript sources, ty over the Python ones, each over a program
    /// generated from the run's resolved module graph (`crate::check_program`).
    ///
    /// A module one checker cannot read (a Python module TypeScript imports,
    /// or the reverse) is declared to it by a stub generated from the module's
    /// lowered HIR, the way `smelt build` writes `.d.ts`/`.pyi` stubs; those
    /// providers (with what they import) are lowered first for that, and only
    /// when the graph has such an edge.
    ///
    /// Nothing else lowers before this: the lowering waits behind the
    /// [`Checked`] report, so its caller decides what checker errors mean
    /// before anything trusts the sources (see `crate::type_gate`).
    ///
    /// # Errors
    ///
    /// When a cross-language provider fails to lower: the full lowering
    /// would fail on the same module.
    pub(crate) fn check(
        mut self,
    ) -> Result<Checked<ReadyLowering<'run>>, Box<dyn std::error::Error>> {
        let mut stubs = self.python_provider_stubs()?;
        let ts_check = loop {
            let ordered = self.sources.iter().collect::<Vec<_>>();
            match crate::ts_facts::analyze_graph(&ModuleGraph::new(&ordered), &stubs)? {
                Analysis::Checked(check) => break *check,
                Analysis::Contradicted(places) => {
                    drop(ordered);
                    crate::published_javascript::forget_types(&mut self.sources, places);
                }
            }
        };
        let ordered = self.sources.iter().collect::<Vec<_>>();
        let graph = ModuleGraph::new(&ordered);
        let typescript_providers = graph.cross_language_providers(Language::TypeScript);
        if !typescript_providers.is_empty() {
            let lowered = self.lower_subset(
                &graph.closure_of(&typescript_providers),
                ts_check.facts.as_ref(),
            )?;
            for provider in typescript_providers {
                if let Some(module) = lowered.module_of(&provider.path) {
                    stubs.add_python(provider, crate::stubs::python_stub(&lowered.krate, module));
                }
            }
        }
        let Ok(python) = timing::measure("manifest.ty_check", || {
            Ok::<_, std::convert::Infallible>(crate::python::check_sources(
                &ordered,
                &self.project_dir,
                &stubs,
            ))
        });
        let report = CheckReport::new(ts_check.language_check(&graph), python);
        let specialization = timing::measure("manifest.specialize", || {
            self.specialize.run(&ordered, ts_check.facts.as_ref())
        })?;
        Ok(Checked::new(
            ReadyLowering {
                run: self,
                specialization,
                ts_check,
                report: report.clone(),
            },
            report,
        ))
    }

    /// The stubs of the Python modules that TypeScript imports. Python lowering reads no
    /// TypeScript facts, so they can be lowered before the TypeScript checker runs.
    fn python_provider_stubs(&self) -> Result<CrossLanguageStubs, Box<dyn std::error::Error>> {
        let ordered = self.sources.iter().collect::<Vec<_>>();
        let graph = ModuleGraph::new(&ordered);
        let mut stubs = CrossLanguageStubs::default();
        let providers = graph.cross_language_providers(Language::Python);
        if providers.is_empty() {
            return Ok(stubs);
        }
        let lowered = self.lower_subset(&graph.closure_of(&providers), None)?;
        for provider in providers {
            if let Some(module) = lowered.module_of(&provider.path) {
                let text = crate::stubs::typescript_stub(&lowered.krate, module);
                stubs.add_typescript(provider, text);
            }
        }
        Ok(stubs)
    }

    /// Lowers `subset` of this run's sources (a dependency-closed part of it,
    /// in run order) on their own, with `ts_facts`, for the stubs of
    /// [`Self::check`]. Every module is lowered unchecked: nothing has been
    /// decided about the sources yet.
    fn lower_subset(
        &self,
        subset: &[&ManifestSource],
        ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    ) -> Result<LoweredCrate, Box<dyn std::error::Error>> {
        let sources = subset
            .iter()
            .map(|source| (*source).clone())
            .collect::<Vec<_>>();
        let ordered = sources.iter().collect::<Vec<_>>();
        let module_names =
            manifest_module_names(&ordered, |source| manifest_module_name(&source.path));
        let run = Self {
            run_order: vec![None; sources.len()],
            file_ids: file_ids(sources.len())?,
            module_names,
            sources,
            specialize: Specialize::Never,
            outside_crate: HashSet::new(),
            // The other language imports these.
            is_imported_elsewhere: true,
            project_dir: self.project_dir.clone(),
            focus: None,
        };
        let unchecked = CheckReport::new(
            crate::type_gate::LanguageCheck::Unverified(
                "lowered for a cross-language stub".to_owned(),
            ),
            crate::type_gate::LanguageCheck::Absent,
        );
        let inputs = ModuleInputs {
            specialization: &PreparedSpecialization::none(),
            ts_facts,
            check: &unchecked,
        };
        lower_run(&run, inputs)
    }
}

/// A run whose sources were checked, ready to lower; see [`ManifestLowering::check`].
pub(crate) struct ReadyLowering<'run> {
    /// The resolved run.
    run: ManifestLowering<'run>,
    /// Materialized specialization data.
    specialization: PreparedSpecialization,
    /// What the TypeScript checker made of the sources (its facts feed lowering).
    ts_check: TsCheck,
    /// The checkers' verdict, which decides how far each source is trusted.
    report: CheckReport,
}

/// What a lowered program tells about its sources, for lowering them again.
#[derive(Default)]
struct Learned {
    /// The Python classes whose members no container keeps as they are.
    left_out: BTreeSet<String>,
    /// The records whose objects own what their type declares and no more, once a record
    /// that is read at a computed key is not one of them.
    closed_records: Option<BTreeSet<String>>,
    /// The records `Object.keys`, `values` and `entries` have to ask what they own.
    asked_records: BTreeSet<String>,
    /// The type parameters without an end of instances.
    endless_params: EndlessParams,
}

impl Learned {
    /// The MIR of `krate`, where anything is asked of it, and whether an open record was found
    /// that the sources have to be lowered again for. Where only names of one are listed, the
    /// list asks the object from here on.
    fn find_open(
        &mut self,
        krate: &mut smelt_hir::Crate,
        asks_more: bool,
    ) -> (Option<smelt_mir::Mir>, bool) {
        while asks_more
            || !krate.keyed_record_reads.is_empty()
            || !krate.listed_records().is_empty()
        {
            let Ok(mir) = lower(krate) else { break };
            let open = open_records_of(&mir);
            let reads_more = !open.read.is_empty() && self.take_from_closed(krate, &open.read);
            self.asked_records.extend(open.listed.iter().cloned());
            if reads_more {
                return (Some(mir), true);
            }
            if open.listed.is_empty() {
                return (Some(mir), false);
            }
            if !krate.ask_listed_names(&open.listed) {
                return (Some(mir), true);
            }
        }
        (None, false)
    }

    /// Take `open`, records of `krate`, from those that are closed. Answers whether one of
    /// them was.
    fn take_from_closed(&mut self, krate: &smelt_hir::Crate, open: &BTreeSet<String>) -> bool {
        let Some(closed) = &mut self.closed_records else {
            let mut closed = record_names(krate);
            closed.retain(|record| !open.contains(record));
            self.closed_records = Some(closed);
            return true;
        };
        let before = closed.len();
        closed.retain(|record| !open.contains(record));
        closed.len() < before
    }
}

/// Whether a Python module of `sources` imports a TypeScript one.
fn python_imports_typescript(sources: &[ManifestSource]) -> bool {
    let is_typescript = |file: &PathBuf| {
        (sources.iter()).any(|source| source.lang.is_typescript() && source.canonical == *file)
    };
    (sources.iter())
        .filter(|source| source.lang == SourceLang::Python)
        .any(|source| source.dependencies.iter().any(is_typescript))
}

/// Runs what every lowering does first, in the order it must happen: the
/// seed scan, then the predeclaration pass, so no module body lowers before
/// the crate-wide facts exist.
fn prepare_run<'run>(
    run: &'run ManifestLowering<'_>,
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    learned: &Learned,
) -> Result<Prepared<'run>, Box<dyn std::error::Error>> {
    let ordered = run.sources.iter().collect::<Vec<_>>();
    let seed = ManifestSeed::scan(&ordered, &run.module_names, run.outside_crate.clone());
    let lowering = SeededLowering::new(seed)
        .in_project(&run.project_dir)
        .imported_elsewhere(run.is_imported_elsewhere)
        .leaving_out(&learned.left_out)
        .with_closed_records(learned.closed_records.as_ref())
        .with_asked_records(&learned.asked_records)
        .with_endless_params(&learned.endless_params)
        .predeclare(&ordered, &run.file_ids, ts_facts)?;
    Ok(Prepared { ordered, lowering })
}

/// Lowers every source of `run` into one crate; the first file that fails stops it.
fn lower_run(
    run: &ManifestLowering<'_>,
    inputs: ModuleInputs<'_>,
) -> Result<LoweredCrate, Box<dyn std::error::Error>> {
    lower_agreeing(run, inputs).1
}

/// [`lower_run`], and what had to be learned for it. Three things are known of the lowered
/// program alone, and the sources are lowered again with them.
///
/// A container keeps the members of an `Enum` as they are where the program asks for
/// them, and the places one container goes to must agree on that
/// (`smelt_codegen_rust::parted_classes`). Where they do not, or where the program does
/// not lower with it, the program is lowered again without: its containers then hold what
/// their types say.
///
/// A record that is read at a computed key may own properties it does not declare
/// (`smelt_codegen_rust::open_records`). What such a read answers has another type then, and
/// so have the records it is put in, which the program did not have before. Nothing is known
/// of those, so they are taken for open: asking for them in turn is one more lowering for
/// each step a value makes from record to record.
///
/// The first lowering finds every open record of the program, and the second is the last one
/// for them unless a function gets a body of its own for one: what that body builds of the
/// record's keys (`Partial<T>`) is then a record it adds properties to.
///
/// A type parameter that grows each time its record is held again has no end of instances
/// (`smelt_hir::endless_params`), and is erased. This is asked first, since a program with
/// one cannot be made into MIR.
///
/// A record listed by its declared properties is asked what it owns instead, where an object
/// of it may own something else (`smelt_codegen_rust::OpenRecords::listed`). A list of names is
/// changed where it is ([`smelt_hir::Crate::ask_listed_names`]).
///
/// Each time adds a class, a type parameter or a record that is asked, or takes a record from those that are closed,
/// of which a program has so many.
fn lower_agreeing(
    run: &ManifestLowering<'_>,
    inputs: ModuleInputs<'_>,
) -> (Learned, Result<LoweredCrate, Box<dyn std::error::Error>>) {
    let mut learned = Learned::default();
    loop {
        let prepared = match prepare_run(run, inputs.ts_facts, &learned) {
            Ok(prepared) => prepared,
            Err(error) => return (learned, Err(error)),
        };
        let kept = prepared.lowering.classes_in_containers();
        let mut lowered = lower_prepared(run, inputs, prepared);
        if let Ok(whole) = &lowered
            && learned.endless_params.extend_from(&whole.krate)
        {
            continue;
        }
        let (mir, opened) = match &mut lowered {
            Ok(whole) => learned.find_open(&mut whole.krate, !kept.is_empty()),
            Err(_) => (None, false),
        };
        let parted = match &mir {
            _ if kept.is_empty() => kept,
            Some(settled) => {
                let start = std::time::Instant::now();
                let parted = smelt_codegen_rust::parted_classes(settled, &kept);
                timing::report("mir.parted_classes", start.elapsed());
                parted
            }
            None => kept,
        };
        if parted.is_empty() && !opened {
            if let Ok(whole) = &mut lowered {
                whole.mir = mir;
            }
            return (learned, lowered);
        }
        learned.left_out.extend(parted);
    }
}

/// The names of the records and classes of `krate`.
fn record_names(krate: &smelt_hir::Crate) -> BTreeSet<String> {
    krate
        .items
        .iter()
        .filter_map(|item| match item {
            smelt_hir::Item::Class(class) => krate.symbols.get(class.name),
            smelt_hir::Item::Interface(interface) => krate.symbols.get(interface.name),
            smelt_hir::Item::Function(_)
            | smelt_hir::Item::TypeAlias(_)
            | smelt_hir::Item::Const(_)
            | smelt_hir::Item::MutableGlobal(_) => None,
        })
        .map(str::to_owned)
        .collect()
}

/// [`smelt_codegen_rust::open_records`], timed.
fn open_records_of(mir: &smelt_mir::Mir) -> OpenRecords {
    let start = std::time::Instant::now();
    let found = smelt_codegen_rust::open_records(mir);
    timing::report("mir.open_records", start.elapsed());
    found
}

/// Lowers every source of `run`, which `prepared` is ready for.
fn lower_prepared(
    run: &ManifestLowering<'_>,
    inputs: ModuleInputs<'_>,
    prepared: Prepared<'_>,
) -> Result<LoweredCrate, Box<dyn std::error::Error>> {
    timing::measure("manifest.frontend_lower", || {
        let Prepared {
            ordered,
            mut lowering,
        } = prepared;
        let mut modules = Vec::new();
        let mut source_modules = vec![None; run.sources.len()];
        for ((source, file_id), name) in ordered.iter().zip(&run.file_ids).zip(&run.module_names) {
            let module = lowering
                .lower_source(source, *file_id, inputs)
                .map_err(|diagnostics| manifest_source_error(source, &diagnostics))?;
            if let Ok(module_idx) = usize::try_from(module.0)
                && let Some(module_value) = lowering.krate_mut().modules.get_mut(module_idx)
            {
                module_value.name.clone_from(name);
                let position = run
                    .sources
                    .iter()
                    .position(|candidate| std::ptr::eq(candidate, *source));
                module_value.run_order =
                    position.and_then(|index| run.run_order.get(index).copied().flatten());
                if let Some(slot) = position.and_then(|index| source_modules.get_mut(index)) {
                    *slot = Some(module);
                }
            }
            modules.push((source.path.display().to_string(), module));
        }
        let unfinished = lowering.whole_program_diagnostics(&ordered, &run.file_ids);
        if let Some(source) = ordered.iter().find(|source| {
            unfinished
                .iter()
                .any(|diagnostic| diagnostic.file == source.path.display().to_string())
        }) {
            return Err(manifest_source_error(source, &unfinished).into());
        }
        let focused = match run.focus {
            Some(index) => modules.into_iter().skip(index).take(1).collect(),
            None => modules,
        };
        let sources = LoweredSources::of(&ordered, &run.file_ids);
        plan_test_imports(&run.sources, &source_modules, lowering.krate_mut());
        smelt_hir::static_calls::specialize_static_calls(lowering.krate_mut());
        let graph = ImportGraph::of(&run.sources);
        mark_on_demand(
            &graph,
            &graph.evaluated_on_demand(),
            &source_modules,
            lowering.krate_mut(),
        );
        lowering.krate_mut().drain_promises_at_exit();
        let marks = smelt_hir::column_marks::read(lowering.krate_mut(), |file| sources.text(file));
        lowering.krate_mut().column_marks = marks;
        let awaiting = importers_of_awaiting(&graph, &source_modules, lowering.krate_mut());
        mark_on_demand(&graph, &awaiting, &source_modules, lowering.krate_mut());
        Ok(LoweredCrate {
            krate: lowering.into_crate(),
            modules: focused,
            sources,
            mir: None,
        })
    })
}

impl ReadyLowering<'_> {
    /// The whole-crate inputs of this run's module lowerings.
    fn module_inputs(&self) -> ModuleInputs<'_> {
        ModuleInputs {
            specialization: &self.specialization,
            ts_facts: self.ts_check.facts.as_ref(),
            check: &self.report,
        }
    }

    /// Lowers every source into one crate; the first file that fails stops it.
    pub(crate) fn lower(self) -> Result<LoweredCrate, Box<dyn std::error::Error>> {
        lower_run(&self.run, self.module_inputs())
    }

    /// Lowers every source, recovering from per-file failures so one pass
    /// enumerates the blockers of the whole crate.
    ///
    /// A file that fails does not stop the run: imports into already-lowered
    /// modules still resolve. A frontend panic is reported as an `internal`
    /// diagnostic and stops the pass, since the shared crate cannot be recovered.
    ///
    /// With `erasure` settings (`smelt check`), every frontend erasure they mark
    /// `warn`/`deny` is appended as an `erasure` diagnostic carrying its severity,
    /// and the type checkers' report as `type-check` diagnostics; `None`
    /// (the probe) reports lowering blockers only.
    pub(crate) fn diagnostics(
        self,
        erasure: Option<&crate::erasure::ErasureSettings>,
    ) -> Result<Vec<ManifestDiagnostic>, Box<dyn std::error::Error>> {
        let _quiet = QuietPanics::install();
        let inputs = self.module_inputs();
        let mut prepared = prepare_run(&self.run, inputs.ts_facts, &Learned::default())?;
        if !prepared.lowering.classes_in_containers().is_empty() {
            let (learned, agreed) = lower_agreeing(&self.run, inputs);
            // One that lowers whole has no blocker to recover from.
            if let Ok(whole) = agreed {
                return Ok(self.reported(&whole.krate, &whole.sources, erasure));
            }
            prepared = prepare_run(&self.run, inputs.ts_facts, &learned)?;
        }
        let Prepared {
            ordered,
            lowering: predeclared,
        } = prepared;
        let mut lowering = RecoverableLowering::new(predeclared);
        let mut diagnostics = Vec::new();
        for (source, file_id) in ordered.iter().zip(&self.run.file_ids) {
            match lowering.lower_source(source, *file_id, inputs) {
                Some(Ok(_module)) => {}
                Some(Err(file_diagnostics)) => diagnostics.extend(file_diagnostics),
                None => {
                    diagnostics.push(ManifestDiagnostic {
                        file: source.path.display().to_string(),
                        category: DiagnosticCategory::Internal,
                        code: "smelt::frontend-panic",
                        message: "frontend panicked while lowering this file; \
                                  remaining modules were not scanned"
                            .to_owned(),
                        line: None,
                        column: None,
                        severity: None,
                    });
                    break;
                }
            }
        }
        // What a module that failed would have called is not known.
        if let RecoverableLowering::Lowering(whole) = &lowering
            && diagnostics.is_empty()
        {
            diagnostics.extend(whole.whole_program_diagnostics(&ordered, &self.run.file_ids));
        }
        // A poisoned crate has no erasure records worth reading.
        if let Some(krate) = lowering.krate() {
            let sources = LoweredSources::of(&ordered, &self.run.file_ids);
            diagnostics.extend(self.reported(krate, &sources, erasure));
        } else if erasure.is_some() {
            diagnostics.extend(self.report.diagnostics());
        }
        Ok(diagnostics)
    }

    /// The erasures of `krate` that the settings `erasure` mark, and what the type
    /// checkers reported; nothing without settings.
    fn reported(
        &self,
        krate: &smelt_hir::Crate,
        sources: &LoweredSources,
        erasure: Option<&crate::erasure::ErasureSettings>,
    ) -> Vec<ManifestDiagnostic> {
        let Some(settings) = erasure else {
            return Vec::new();
        };
        let mut found = erasure_diagnostics(krate, sources, &self.run.project_dir, settings);
        found.extend(self.report.diagnostics());
        found
    }
}

/// A run ready to lower its first module; see [`ReadyLowering::prepare`].
struct Prepared<'run> {
    /// Every source of the run, in dependency order.
    ordered: Vec<&'run ManifestSource>,
    /// The predeclared lowering context.
    lowering: PredeclaredLowering,
}

/// The name of the module a program enters through.
const ENTRY_MODULE_NAME: &str = "main";

/// `sources` reordered dependency-first (see [`order_manifest_sources`]).
fn in_dependency_order(sources: Vec<ManifestSource>) -> Vec<ManifestSource> {
    let order = order_manifest_sources(&sources);
    let mut slots = sources.into_iter().map(Some).collect::<Vec<_>>();
    order
        .into_iter()
        .filter_map(|index| slots.get_mut(index).and_then(Option::take))
        .collect()
}

/// One frontend file id per source, or an error when they do not fit.
fn file_ids(count: usize) -> Result<Vec<FileId>, io::Error> {
    (0..count)
        .map(|index| {
            u32::try_from(index).map(FileId).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("too many source files: {error}"),
                )
            })
        })
        .collect()
}

/// One categorized diagnostic from a whole-crate recoverable lowering, tagged
/// with the file it came from. Serializes directly for `--message-format json`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ManifestDiagnostic {
    /// Source file the diagnostic refers to.
    pub(crate) file: String,
    /// Coarse classification used for grouping.
    pub(crate) category: DiagnosticCategory,
    /// Stable per-site diagnostic code.
    pub(crate) code: &'static str,
    /// Human-readable message.
    pub(crate) message: String,
    /// 1-based line of the diagnostic's span start, when the frontend
    /// reported a span inside this file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) line: Option<u32>,
    /// 1-based column (in UTF-8 bytes) of the span start; see `line`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<u32>,
    /// `warning` or `error` for an erasure diagnostic; omitted for lowering
    /// diagnostics, which are always errors (the field is additive so existing
    /// consumers of the JSON keep working).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) severity: Option<Severity>,
}

/// Severity of an erasure or type-check diagnostic, serialized as `warning` /
/// `error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Severity {
    /// The erasure reason is set to `warn`, or the checker warned.
    Warning,
    /// The erasure reason is set to `deny`, or the checker found an error.
    Error,
}

thread_local! {
    /// How many [`QuietPanics`] guards are alive on this thread.
    static QUIET_PANIC_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Installs, once per process, the panic hook that consults [`QUIET_PANIC_DEPTH`].
static QUIET_PANIC_HOOK: std::sync::Once = std::sync::Once::new();

/// RAII guard that silences panic messages on the current thread while alive.
///
/// Used by recoverable/probing lowering where individual-file panics are caught
/// and reported rather than aborting the process.
///
/// Swapping the process-global hook per guard is unsound under threads (one
/// thread's restore clobbers another's silence) and under nesting dropped out
/// of order. Instead a single hook is installed once for the whole process: it
/// wraps whatever hook was active then and forwards to it unless the panicking
/// thread holds at least one guard. Guards only bump a thread-local depth, so
/// they nest freely and never affect other threads. The guard is `!Send`
/// because the depth it decrements on drop belongs to the creating thread.
pub(crate) struct QuietPanics {
    /// Ties the guard to the thread whose depth it incremented.
    _not_send: std::marker::PhantomData<*const ()>,
}

impl QuietPanics {
    /// Silence panic messages on this thread until the guard drops.
    pub(crate) fn install() -> Self {
        QUIET_PANIC_HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if QUIET_PANIC_DEPTH.with(std::cell::Cell::get) == 0 {
                    previous(info);
                }
            }));
        });
        QUIET_PANIC_DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
        Self {
            _not_send: std::marker::PhantomData,
        }
    }
}

impl Drop for QuietPanics {
    /// Leave this guard's quiet scope on the current thread.
    fn drop(&mut self) {
        QUIET_PANIC_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

/// Lowers HIR to MIR, runs optimizations, and validates the result: the
/// stage after source lowering that every MIR consumer (crate emission, the
/// typedness and list-escape reports, `dump-mir`) shares.
pub(crate) fn lower_to_optimized_mir(
    krate: &smelt_hir::Crate,
) -> Result<smelt_mir::Mir, Box<dyn std::error::Error>> {
    lower_to_emittable_mir(krate, None).map(|lowered| lowered.mir.into_mir())
}

/// The optimized MIR as crate emission reads it.
pub(crate) struct EmittableMir {
    /// The optimized MIR, implicit generics settled.
    pub(crate) mir: PlannedMir,
    /// The `explicit-any` erasures of the implicit type parameters settled
    /// back to the erased carrier.
    pub(crate) settled: Vec<smelt_hir::ErasureRecord>,
}

/// [`lower_to_optimized_mir`], also returning the `explicit-any` erasures of the implicit type parameters
/// settled back to the erased carrier
/// (`smelt_codegen_rust::settle_implicit_generics`). Every consumer of the
/// optimized MIR reads it settled, so the generated crate and the typedness
/// measurement see the same program.
///
/// Whether a property can hold a value its type does not have, or have a getter its
/// record does not tell of, is known of the lowered program alone. Where one does, the
/// program is lowered again with that (`smelt_codegen_rust::with_facts_of`).
///
/// It is asked before it is optimized, so that only the lowering runs twice. Settling
/// its types can leave a value without one that had a type parameter, so it is asked
/// once more after that; what it told before is not new any more.
///
/// `lowered` is the MIR of `krate` where there is one ([`LoweredCrate::mir`]).
pub(crate) fn lower_to_emittable_mir(
    krate: &smelt_hir::Crate,
    lowered: Option<smelt_mir::Mir>,
) -> Result<EmittableMir, Box<dyn std::error::Error>> {
    let first = lowered.map_or_else(|| lower(krate), Ok)?;
    let mut planned = PlannedMir::from(first);
    let told = facts_of(krate, &planned);
    if let Some(asking) = &told {
        planned = lower(asking)?.into();
    }
    let settled = optimize_and_settle(planned.into_mir())?;
    facts_of(told.as_ref().unwrap_or(krate), &settled.mir)
        .map_or(Ok(settled), |asking| optimize_and_settle(lower(&asking)?))
}

/// [`smelt_codegen_rust::with_facts_of`], timed.
fn facts_of(krate: &smelt_hir::Crate, mir: &PlannedMir) -> Option<smelt_hir::Crate> {
    let start = std::time::Instant::now();
    let told = smelt_codegen_rust::with_facts_of(krate, mir);
    timing::report("mir.facts", start.elapsed());
    told
}

/// Lowers `krate`.
fn lower(krate: &smelt_hir::Crate) -> Result<smelt_mir::Mir, io::Error> {
    smelt_mir::lower_observed(krate, timing::report)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
}

/// Optimizes `lowered` and settles its types.
fn optimize_and_settle(
    mut lowered: smelt_mir::Mir,
) -> Result<EmittableMir, Box<dyn std::error::Error>> {
    // First, so that the optimizer drops the class values that this leaves unread.
    smelt_codegen_rust::settle_class_receivers(&mut lowered);
    let mut mir = smelt_mir::optimize_observed(lowered, timing::report)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    let mut settled = smelt_codegen_rust::settle_implicit_generics(&mut mir);
    settled.extend(
        smelt_codegen_rust::settle_argument_lists(&mut mir)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?,
    );
    smelt_codegen_rust::settle_function_arguments(&mut mir);
    smelt_codegen_rust::settle_class_getter_slots(&mut mir);
    smelt_codegen_rust::settle_destination_instances(&mut mir);
    smelt_codegen_rust::settle_declared_values(&mut mir);
    smelt_mir::drop_unused_records(&mut mir);
    Ok(EmittableMir {
        mir: mir.into(),
        settled,
    })
}

/// Whether panic messages are currently silenced on this thread.
#[cfg(test)]
fn panics_are_quiet() -> bool {
    QUIET_PANIC_DEPTH.with(std::cell::Cell::get) > 0
}

/// The typed-version lookup inputs for a manifest build: the manifest
/// directory is the root `.sound/` and the project's `package.json` are found
/// from, and the manifest's (plus the command line's) defines decide `when`.
fn sound_settings(config: &Config, manifest_dir: &Path) -> SoundSettings {
    let root = if manifest_dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        manifest_dir
    };
    SoundSettings {
        root: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
        defines: config.defines(),
    }
}

/// The position of each source's module body in program start-up, by
/// position in `sources`: `None` for a module that does not run.
///
/// JavaScript evaluates a module graph depth-first, each module once, a
/// module's imports before its own body; Python runs an imported module's body
/// at its first import the same way. Several entries run in the order the
/// manifest lists them, as `import "./a"; import "./b"` would, and a module two
/// entries share runs once, before the first. Only modules an entry reaches
/// run: a test module or a source no entry imports is `None`.
pub(crate) fn module_run_order(
    sources: &[ManifestSource],
    entries: &[PathBuf],
) -> Vec<Option<u32>> {
    let index = source_index(sources);
    let roots = entries
        .iter()
        .filter_map(|entry| index.get(canonical_path(entry).as_path()).copied());
    let mut order = vec![None; sources.len()];
    for (next, position) in ImportGraph::of(sources)
        .evaluation_order(roots)
        .into_iter()
        .enumerate()
    {
        if let Some(slot) = order.get_mut(position) {
            *slot = u32::try_from(next).ok();
        }
    }
    order
}

/// Which sources evaluate which, resolved once for every walk of the program.
///
/// An `import type` is no edge: it leaves nothing in the program, so the module
/// it names is evaluated where a value import first reaches it, or never.
struct ImportGraph {
    /// The positions of the sources each source evaluates before itself, in
    /// source order.
    imports: Vec<Vec<usize>>,
    /// The positions of the sources each source evaluates when its code asks
    /// for them ([`ManifestSource::loaded_imports`]).
    loads: Vec<Vec<usize>>,
}

/// A module evaluated when code asks for it, and what evaluating it does.
struct LoadedSource {
    /// The modules evaluating it evaluates, itself last, in the order they run.
    order: Vec<usize>,
    /// The modules that can be running meanwhile: each asks for it, directly or
    /// through others.
    running: Vec<usize>,
    /// Whether evaluating it can run one that asks for it.
    cyclic: bool,
}

impl ImportGraph {
    /// The graph of `sources`.
    fn of<S: Borrow<ManifestSource>>(sources: &[S]) -> Self {
        let index = source_index(sources);
        let positions = |paths: &[PathBuf]| -> Vec<usize> {
            paths
                .iter()
                .filter_map(|path| index.get(path.as_path()).copied())
                .collect()
        };
        let edges = |of: fn(&ManifestSource) -> &[PathBuf]| -> Vec<Vec<usize>> {
            sources
                .iter()
                .map(|source| positions(of(source.borrow())))
                .collect()
        };
        Self {
            imports: edges(|source| &source.evaluated_imports),
            loads: edges(|source| &source.loaded_imports),
        }
    }

    /// The modules some code asks for, in the order of their positions.
    fn loaded(&self) -> Vec<LoadedSource> {
        let mut roots: Vec<usize> = self.loads.iter().flatten().copied().collect();
        roots.sort_unstable();
        roots.dedup();
        roots
            .into_iter()
            .map(|root| {
                let running: Vec<usize> = (0..self.imports.len())
                    .filter(|&module| module != root && self.reached(module).contains(&root))
                    .collect();
                let reached = self.reached(root);
                LoadedSource {
                    order: self.evaluation_order(std::iter::once(root)),
                    cyclic: running.iter().any(|module| reached.contains(module)),
                    running,
                }
            })
            .collect()
    }

    /// Every module evaluating the modules some code asks for evaluates.
    fn evaluated_on_demand(&self) -> Vec<usize> {
        self.evaluation_order(self.loads.iter().flatten().copied())
    }

    /// The modules running `module` can evaluate, at start or on demand, itself
    /// included.
    fn reached(&self, module: usize) -> HashSet<usize> {
        let mut reached = HashSet::new();
        let mut pending = vec![module];
        while let Some(next) = pending.pop() {
            if reached.insert(next) {
                let edges = [&self.imports, &self.loads];
                pending.extend(edges.iter().filter_map(|edge| edge.get(next)).flatten());
            }
        }
        reached
    }

    /// The positions of the modules evaluating `roots` evaluates, in the order
    /// they run: depth-first, each module once, a module's imports (in source
    /// order) before its own body.
    fn evaluation_order(&self, roots: impl Iterator<Item = usize>) -> Vec<usize> {
        let mut order = Vec::new();
        let mut entered = vec![false; self.imports.len()];
        for root in roots {
            // Iterative post-order: (module, whether its imports are done).
            let mut stack = vec![(root, false)];
            while let Some((current, imports_done)) = stack.pop() {
                if imports_done {
                    order.push(current);
                    continue;
                }
                if entered.get(current).copied().unwrap_or(true) {
                    continue;
                }
                if let Some(flag) = entered.get_mut(current) {
                    *flag = true;
                }
                stack.push((current, true));
                // Pushed in reverse so the first import runs first.
                for &target in self.imports.get(current).into_iter().flatten().rev() {
                    if !entered.get(target).copied().unwrap_or(true) {
                        stack.push((target, false));
                    }
                }
            }
        }
        order
    }
}

/// The ways the program `sources` runs (`smelt_frontend_ts::ProgramRun`), by
/// position: each entry and each test file on its own, with the modules
/// evaluating it evaluates, in order. The sources no such run reaches, not even
/// by code that asks for a module, run together, as entries of their own.
fn program_runs(sources: &[&ManifestSource]) -> Vec<(Vec<usize>, Vec<usize>)> {
    let graph = ImportGraph::of(sources);
    let mut runs: Vec<(Vec<usize>, Vec<usize>)> = sources
        .iter()
        .enumerate()
        .filter(|(_, source)| source.is_entry || source.is_test)
        .map(|(root, _)| (vec![root], graph.evaluation_order(std::iter::once(root))))
        .collect();
    let reached: HashSet<usize> = runs
        .iter()
        .flat_map(|(roots, _)| roots.iter().flat_map(|&root| graph.reached(root)))
        .collect();
    let rest: Vec<usize> = (0..sources.len())
        .filter(|position| !reached.contains(position))
        .collect();
    if !rest.is_empty() {
        let order = graph.evaluation_order(rest.iter().copied());
        runs.push((rest, order));
    }
    runs
}

/// Tells the back end that the modules at `positions` are evaluated by whoever
/// asks first, and what each imports.
///
/// `modules` holds each source's lowered module, by position.
fn mark_on_demand(
    graph: &ImportGraph,
    positions: &[usize],
    modules: &[Option<ModuleId>],
    krate: &mut smelt_hir::Crate,
) {
    let index_of = |position: usize| {
        let module = modules.get(position).copied().flatten()?;
        usize::try_from(module.0).ok()
    };
    for &position in positions {
        let imports = graph
            .imports
            .get(position)
            .into_iter()
            .flatten()
            .filter_map(|&import| Some(krate.modules.get(index_of(import)?)?.source.file))
            .collect();
        if let Some(module) = index_of(position).and_then(|index| krate.modules.get_mut(index)) {
            module.on_demand = Some(imports);
        }
    }
}

/// The modules start-up evaluates whose importers have to wait for them, but the
/// last one, which is the program's `main`: each that awaits at top level, and
/// each that imports one.
fn importers_of_awaiting(
    graph: &ImportGraph,
    modules: &[Option<ModuleId>],
    krate: &smelt_hir::Crate,
) -> Vec<usize> {
    let module_at = |position: usize| {
        let module = modules.get(position).copied().flatten()?;
        krate.modules.get(usize::try_from(module.0).ok()?)
    };
    let started: Vec<(u32, usize)> = (0..modules.len())
        .filter_map(|position| Some((module_at(position)?.run_order?, position)))
        .collect();
    let last = started.iter().max().map(|(_, position)| *position);
    let awaiting: HashSet<usize> = started
        .iter()
        .map(|(_, position)| *position)
        .filter(|&position| {
            Some(position) != last
                && module_at(position).is_some_and(|module| {
                    module.is_async && module.source.language == smelt_hir::Language::TypeScript
                })
        })
        .collect();
    started
        .iter()
        .map(|(_, position)| *position)
        .filter(|&position| {
            Some(position) != last
                && graph
                    .evaluation_order(std::iter::once(position))
                    .iter()
                    .any(|evaluated| awaiting.contains(evaluated))
        })
        .collect()
}

/// Gives each test plan the bodies of the modules its file imports, in the
/// order they evaluate, as Node evaluates them before the file's own body.
///
/// `modules` holds each source's lowered module, by position in `sources`.
fn plan_test_imports(
    sources: &[ManifestSource],
    modules: &[Option<ModuleId>],
    krate: &mut smelt_hir::Crate,
) {
    let body_of = |lowered: &smelt_hir::Crate, position: usize| {
        let module = modules.get(position).copied().flatten()?;
        lowered.modules.get(usize::try_from(module.0).ok()?)?.body
    };
    let graph = ImportGraph::of(sources);
    let mut imports = Vec::new();
    for position in 0..sources.len() {
        let Some(body) = body_of(krate, position) else {
            continue;
        };
        if !krate
            .test_plans
            .iter()
            .any(|plan| plan.module_body == Some(body))
        {
            continue;
        }
        let bodies = graph
            .evaluation_order(std::iter::once(position))
            .into_iter()
            .filter(|&imported| imported != position)
            .filter_map(|imported| body_of(krate, imported))
            .collect::<Vec<_>>();
        imports.push((body, bodies));
    }
    for (body, bodies) in imports {
        for plan in &mut krate.test_plans {
            if plan.module_body == Some(body) {
                plan.import_bodies.clone_from(&bodies);
            }
        }
    }
}

/// Marks every source whose path is one of `entries` as a program entry.
///
/// Paths compare canonical, so a manifest spelling and the
/// closure's resolved path of the same file agree.
fn mark_entries(sources: &mut [ManifestSource], entries: impl Iterator<Item = PathBuf>) {
    let entry_paths: HashSet<PathBuf> = entries.map(|path| canonical_path(&path)).collect();
    for source in sources {
        source.is_entry = entry_paths.contains(&source.canonical);
    }
}

/// Marks every source whose path is one of `tests` as a test file; paths compare
/// as in [`mark_entries`].
fn mark_tests(sources: &mut [ManifestSource], tests: &[PathBuf]) {
    let test_paths: HashSet<PathBuf> = tests.iter().map(|path| canonical_path(path)).collect();
    for source in sources {
        source.is_test = test_paths.contains(&source.canonical);
    }
}

/// Returns explicitly listed entries plus the test files discovered by glob.
///
/// Any root source whose manifest-relative path matches a `[sources] exclude`
/// glob is removed before dependency resolution. Because excluded specs are
/// leaf test files that nothing imports, dropping them from the root set keeps
/// them out of the whole-crate build entirely.
fn manifest_root_paths(
    config: &Config,
    manifest_dir: &Path,
    test_paths: &[PathBuf],
) -> Vec<PathBuf> {
    let mut paths = config
        .entries()
        .iter()
        .map(|path| resolve_manifest_path(manifest_dir, path))
        .collect::<Vec<_>>();
    paths.extend_from_slice(test_paths);
    retain_included_paths(&mut paths, config.source_excludes(), manifest_dir);
    paths.sort();
    paths.dedup();
    paths
}

/// The crate-level host-global override set, scanned from every TypeScript source.
///
/// The scan runs once before per-file lowering so a `globalThis.<Name> =` write
/// in any module (typically a spec file) activates the dynamic override
/// machinery — presence guards, `new` dispatch, reads — in the module that
/// defines the predicate, even though that module lowers first.
fn scan_written_host_globals(sources: &[&ManifestSource]) -> HashSet<String> {
    sources
        .iter()
        .filter(|source| source.lang.is_typescript())
        .flat_map(|source| {
            smelt_frontend_ts::scan_written_host_globals(
                &source.source,
                &source.path.display().to_string(),
            )
        })
        .collect()
}

/// Whether any TypeScript source sets an object integrity level; see
/// `HirCtx::sets_integrity_levels`.
fn scan_sets_integrity_levels(sources: &[&ManifestSource]) -> bool {
    sources
        .iter()
        .filter(|source| source.lang.is_typescript())
        .any(|source| {
            smelt_frontend_ts::scan_sets_integrity_levels(
                &source.source,
                &source.path.display().to_string(),
            )
        })
}

/// Whether any TypeScript source makes an iterator of its own.
fn scan_makes_iterators(sources: &[&ManifestSource]) -> bool {
    sources
        .iter()
        .filter(|source| source.lang.is_typescript())
        .any(|source| {
            smelt_frontend_ts::scan_makes_iterators(
                &source.source,
                &source.path.display().to_string(),
            )
        })
}

/// Crate-unique module identity for each source path.
///
/// Pairs each source with the collision-free module name
/// [`manifest_module_names`] already computes for module BODIES, so a
/// module-private item's qualified Rust name depends on the module's place in
/// the crate rather than on the absolute path the compiler was handed (H55).
fn manifest_module_identities(
    sources: &[&ManifestSource],
    names: &[String],
) -> HashMap<String, String> {
    names
        .iter()
        .zip(sources.iter())
        .map(|(name, source)| (source.path.display().to_string(), name.clone()))
        .collect()
}

/// Rust-facing class names for class names that more than one module declares.
///
/// Class identity in HIR is the class's name symbol, so two modules exporting a
/// class of the same name interned ONE symbol for two different classes and
/// every method of the loser reported "unknown class method". Hono's two `Node`
/// classes (`router/trie-router/node.ts` and `router/reg-exp-router/node.ts`)
/// are the case that found it.
///
/// The scheme is the one [`manifest_module_names`] already uses for module
/// bodies, for the same reason and with the same shape: a name declared by
/// exactly one module is absent from the result and keeps its bare spelling, so
/// every existing golden stays byte-identical, and among several declarations
/// the LAST in dependency order keeps the bare name while earlier ones take a
/// stable ordinal suffix (`Node_1`, `Node_2`, ...).
///
/// A global type is one declaration, however many modules write a part of it
/// (`declare global`), and has one spelling.
///
/// A host class (`Map`, `Error`) that some module names is one more declaration
/// of its name, the last: it keeps the bare spelling, and a class of the
/// program by that name takes a suffix.
///
/// The result maps EVERY module that declares an ambiguous name, including the
/// one whose rendering is the bare spelling (which maps the name to itself).
/// The map is therefore also the answer to "does this module declare this
/// ambiguous name", which is what makes the frontend bind the name in the
/// module's own scope rather than resolve it through the crate-wide by-name
/// item map — see the frontend's `class_declaration`.
///
/// Only the Rust rendering changes; the frontend records the source spelling as
/// the symbol's original name, because `instanceof` and `__smelt_class` read
/// that and JavaScript answers `Node` for both classes.
fn manifest_type_renames(
    sources: &[&ManifestSource],
    scanned: &[ScannedTypeNames],
) -> HashMap<ModuleKey, HashMap<String, String>> {
    let mut totals = HashMap::<&str, usize>::new();
    let mut globals = HashSet::new();
    for name in scanned.iter().flat_map(|module| &module.declared) {
        if name.is_global && !globals.insert(name.path.as_str()) {
            continue;
        }
        let total = totals.entry(name.path.as_str()).or_insert(0);
        *total = total.saturating_add(1);
    }
    let hosts: HashSet<_> = scanned
        .iter()
        .flat_map(|module| &module.host_classes)
        .collect();
    for (name, total) in &mut totals {
        if !globals.contains(name) && hosts.contains(&(*name).to_owned()) {
            *total = total.saturating_add(1);
        }
    }
    let mut global_spellings = HashMap::<&str, String>::new();
    let mut seen = HashMap::<&str, usize>::new();
    let mut renames = HashMap::<ModuleKey, HashMap<String, String>>::new();
    for (source, ScannedTypeNames { declared, .. }) in sources.iter().zip(scanned) {
        let mut spellings = HashMap::new();
        for DeclaredTypeName {
            path: name,
            is_global,
        } in declared
        {
            let total = totals.get(name.as_str()).copied().unwrap_or(1);
            if total == 1 {
                continue;
            }
            if *is_global && let Some(rendered) = global_spellings.get(name.as_str()) {
                spellings.insert(name.clone(), rendered.clone());
                continue;
            }
            let ordinal = seen.entry(name.as_str()).or_insert(0);
            *ordinal = ordinal.saturating_add(1);
            // The module that keeps the BARE spelling gets an entry too,
            // mapping the name to itself. It is not a rename — the Rust name is
            // unchanged — but it is what tells the frontend "this module
            // declares this ambiguous name", so the frontend binds the name in
            // the module's own scope instead of resolving it through the
            // crate-wide by-name item map, whose entry for an ambiguous
            // spelling is whichever module registered last. Without it, the
            // winner's own `Node<T>` annotation resolved to the LOSER's class
            // (Hono's trie router read the reg-exp router's `#children`).
            let rendered = if *ordinal == total {
                name.clone()
            } else {
                format!("{name}_{ordinal}")
            };
            if *is_global {
                global_spellings.insert(name, rendered.clone());
            }
            spellings.insert(name.clone(), rendered);
        }
        if !spellings.is_empty() {
            let module = ModuleKey::of_path(&source.path.display().to_string());
            renames.insert(module, spellings);
        }
    }
    if std::env::var_os("SMELT_DEBUG_TYPE_RENAMES").is_some() {
        for (path, map) in &renames {
            for (name, rendered) in map {
                eprintln!("[type-rename] {path:?}: {name} -> {rendered}");
            }
        }
    }
    renames
}

/// Each TypeScript source's top-level type names, in source order: the one
/// scan both [`manifest_type_renames`] and `HirCtx::top_level_type_names`
/// are derived from.
fn manifest_declared_type_names(sources: &[&ManifestSource]) -> Vec<ScannedTypeNames> {
    sources
        .iter()
        .map(|source| {
            let path = source.path.display().to_string();
            if source.lang.is_typescript() {
                smelt_frontend_ts::scan_declared_type_names(&source.source, &path)
            } else {
                ScannedTypeNames::default()
            }
        })
        .collect()
}

/// Canonical paths of project sources the dependency closure did not reach.
///
/// The manifest's source roots (with `[sources] exclude` already applied by
/// [`discover_source_files`]) minus the sources being lowered. A module in this
/// set is one this project owns and the crate does not have, which is the one
/// case where a type reference to a name imported from it can say so instead of
/// erasing to a nominal class (`HirCtx::project_sources_outside_crate`).
///
/// Paths are canonicalized so they match the module keys the frontend builds
/// for an import specifier. A path that cannot
/// be canonicalized is skipped rather than compared in a second spelling: a key
/// that never matches would only make the check silently inert.
fn sources_outside_crate(
    config: &Config,
    manifest_dir: &Path,
    lowered: &[&ManifestSource],
) -> HashSet<String> {
    let Ok(project_sources) = discover_source_files(config, manifest_dir) else {
        return HashSet::new();
    };
    let in_crate = lowered
        .iter()
        .map(|source| source.canonical.as_path())
        .collect::<HashSet<_>>();
    project_sources
        .into_iter()
        .filter_map(|path| fs::canonicalize(path).ok())
        .filter(|path| !in_crate.contains(path.as_path()))
        .map(|path| path.display().to_string())
        .collect()
}

/// The build error for a manifest source the frontend rejected.
///
/// A project source reports its path and diagnostics as it always has. A file
/// laid by a package's typed version (see [`crate::sound`]) is reported as that
/// typed version's error, adapting Bun's `TS100021` ("The typed version of 'X'
/// in .sound/X has type errors (N), the first at F. Fix it, or remove it to
/// compile 'X' untyped."): in Bun a type error in a typed version stops the
/// build, and Smelt's frontend rejecting the laid text is the same event —
/// the text claims types Smelt cannot lower. Smelt's diagnostics carry no
/// line and column, so the error names the file and the first diagnostic's
/// message where Bun names a position, and keeps the full diagnostic list
/// below it. Removing the typed version is a real way out: the package is then
/// resolved as installed.
fn manifest_source_error(
    source: &ManifestSource,
    diagnostics: &[ManifestDiagnostic],
) -> SourceRejected {
    let path = source.path.display();
    let listed = diagnostics
        .iter()
        .map(ManifestDiagnostic::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let Some(origin) = &source.typed_version else {
        return SourceRejected(listed);
    };
    let first = diagnostics.first().map_or_else(String::new, |diagnostic| {
        format!(": {}", diagnostic.message)
    });
    SourceRejected(format!(
        "error: the typed version of '{name}' in {shown} is rejected by Smelt's frontend ({count} diagnostic{plural}), the first at {path}{first}. Fix it, or remove it to compile '{name}' untyped.\n{listed}",
        name = origin.name,
        shown = origin.shown,
        count = diagnostics.len(),
        plural = if diagnostics.len() == 1 { "" } else { "s" },
    ))
}

/// A manifest source the frontend rejected: its diagnostics, one per line in
/// the `file:line:column: error[code]: message` form compilers print, so the
/// build's error reads as one (its `Debug` is the same text, which is what
/// the CLI prints).
struct SourceRejected(String);

impl std::fmt::Display for SourceRejected {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::fmt::Debug for SourceRejected {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SourceRejected {}

impl std::fmt::Display for ManifestDiagnostic {
    /// `file:line:column: severity[code]: message`, the position omitted when
    /// the frontend reported none inside the file.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let severity = match self.severity {
            Some(Severity::Warning) => "warning",
            Some(Severity::Error) | None => "error",
        };
        match (self.line, self.column) {
            (Some(line), Some(column)) => write!(formatter, "{}:{line}:{column}: ", self.file)?,
            (Some(line), None) => write!(formatter, "{}:{line}: ", self.file)?,
            _ => write!(formatter, "{}: ", self.file)?,
        }
        write!(formatter, "{severity}[{}]: {}", self.code, self.message)
    }
}

/// The frontend erasures `settings` marks `warn`/`deny`, as diagnostics.
fn erasure_diagnostics(
    krate: &smelt_hir::Crate,
    sources: &LoweredSources,
    manifest_dir: &Path,
    settings: &crate::erasure::ErasureSettings,
) -> Vec<ManifestDiagnostic> {
    crate::erasure::resolve(krate, sources, &[], manifest_dir, settings)
        .into_iter()
        .filter_map(|record| {
            let severity = match record.severity.as_str() {
                "warn" => Severity::Warning,
                "deny" => Severity::Error,
                _ => return None,
            };
            let reason = smelt_hir::ErasureReason::named(&record.reason)?;
            Some(ManifestDiagnostic {
                file: record.file.clone(),
                category: DiagnosticCategory::Erasure,
                code: reason.info().code,
                message: crate::erasure::message(&record),
                line: Some(record.line),
                column: Some(record.column),
                severity: Some(severity),
            })
        })
        .collect()
}

/// Build per-file [`ManifestDiagnostic`]s from a frontend's categorized errors.
///
/// Each error carries the byte offset of its span start when the span lies in
/// `file` (`None` otherwise); it is resolved against `source` to the 1-based
/// line/column a reader can jump to.
pub(crate) fn manifest_diagnostics(
    file: &str,
    source: &str,
    errors: impl Iterator<Item = (DiagnosticCategory, &'static str, String, Option<u32>)>,
) -> Vec<ManifestDiagnostic> {
    errors
        .map(|(category, code, message, offset)| {
            let (line, column) = offset
                .and_then(|offset| source_line_column(source, offset))
                .map_or((None, None), |(line, column)| (Some(line), Some(column)));
            ManifestDiagnostic {
                file: file.to_owned(),
                category,
                code,
                message,
                line,
                column,
                severity: None,
            }
        })
        .collect()
}

/// Resolve a byte offset in `source` to a 1-based `(line, column)` pair.
///
/// The column counts UTF-8 bytes from the line start. Returns `None` for an
/// offset past the end of `source` (a span from synthesized code).
pub(crate) fn source_line_column(source: &str, offset: u32) -> Option<(u32, u32)> {
    smelt_hir::line_col(source, offset)
}

/// Returns the generated Rust function name for a manifest module body.
fn manifest_module_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("main");
    if stem != "index" {
        return stem.to_owned();
    }
    path.parent()
        .and_then(Path::file_name)
        .and_then(|parent| parent.to_str())
        .map_or_else(|| stem.to_owned(), |parent| format!("{parent}_{stem}"))
}

/// Returns collision-free Rust function names for manifest module bodies.
///
/// Dependency sorting can place two files with the same stem in one HIR crate,
/// such as `src/main.py` importing `src/lib/main.ts`. Both frontends lower
/// module-level statements as a module body, and MIR lowering uses the module
/// name as the emitted Rust function name. This helper keeps the final
/// colliding module body under the plain name so an entry file named `main`
/// still emits the executable `fn main()`, while earlier collisions receive a
/// stable ordinal suffix.
fn manifest_module_names(
    sources: &[&ManifestSource],
    base_name: impl Fn(&ManifestSource) -> String,
) -> Vec<String> {
    let bases = sources
        .iter()
        .map(|source| base_name(source))
        .collect::<Vec<_>>();
    let mut totals = HashMap::<String, usize>::new();
    for base in &bases {
        let total = totals.entry(base.clone()).or_insert(0);
        *total = total.saturating_add(1);
    }
    let mut seen = HashMap::<String, usize>::new();
    bases
        .into_iter()
        .map(|base| {
            let total = totals.get(&base).copied().unwrap_or(1);
            if total == 1 {
                return base;
            }
            let ordinal = seen.entry(base.clone()).or_insert(0);
            *ordinal = ordinal.saturating_add(1);
            if *ordinal == total {
                base
            } else {
                format!("{base}_{ordinal}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! Unit tests for panic silencing.

    use super::{QuietPanics, module_run_order, panics_are_quiet};
    use crate::manifest::{dependency_closure, read_manifest_source};

    /// One file is one source however it is spelled (`..`, a symlinked
    /// directory), and the run order finds an entry and an import by either
    /// spelling. The paths are resolved when a source is read: the links are
    /// gone by the time the order is computed.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails fast on what it set up")]
    fn every_spelling_of_a_file_is_one_source() {
        let directory = tempfile::tempdir().expect("directory");
        let real = directory.path().join("real");
        std::fs::create_dir_all(real.join("lib")).expect("directory");
        std::fs::write(real.join("main.ts"), "import { b } from './lib/b';\nb;\n").expect("source");
        std::fs::write(real.join("lib/b.ts"), "export const b = 1;\n").expect("source");
        let link = directory.path().join("link");
        std::os::unix::fs::symlink(&real, &link).expect("link");

        let roots = [
            link.join("main.ts"),
            real.join("lib/../lib/b.ts"),
            link.join("lib/b.ts"),
        ]
        .map(read_manifest_source)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .expect("sources");
        let sources = dependency_closure(roots, &[], &link, &[], None).expect("closure");
        std::fs::remove_file(&link).expect("link");

        let names = sources
            .iter()
            .map(|source| source.path.file_name().and_then(|name| name.to_str()))
            .collect::<Vec<_>>();
        assert_eq!(names, [Some("main.ts"), Some("b.ts")]);
        let order = module_run_order(&sources, &[real.join("lib/../main.ts")]);
        assert_eq!(order, [Some(1), Some(0)], "b runs before main imports it");
    }

    #[test]
    fn quiet_panics_nest_and_stay_on_their_thread() {
        assert!(!panics_are_quiet());
        let outer = QuietPanics::install();
        {
            let _inner = QuietPanics::install();
            assert!(panics_are_quiet());
            // Another thread is never silenced by this thread's guards.
            let other = std::thread::spawn(panics_are_quiet)
                .join()
                .expect("thread ran");
            assert!(!other);
        }
        // Dropping the inner guard keeps the outer one in force.
        assert!(panics_are_quiet());
        drop(outer);
        assert!(!panics_are_quiet());
    }

    #[test]
    fn quiet_panics_survive_out_of_order_drops() {
        let first = QuietPanics::install();
        let second = QuietPanics::install();
        drop(first);
        assert!(panics_are_quiet());
        drop(second);
        assert!(!panics_are_quiet());
    }

    /// Severity keeps the JSON spelling `check --message-format json` emits.
    #[test]
    fn severity_serializes_as_before() {
        assert_eq!(
            serde_json::to_string(&super::Severity::Warning).expect("serializes"),
            r#""warning""#
        );
        assert_eq!(
            serde_json::to_string(&super::Severity::Error).expect("serializes"),
            r#""error""#
        );
    }
}
