//! Python frontend integration, isolated behind the `python` cargo feature.
//!
//! Every direct use of [`smelt_frontend_py`] lives in this module. That crate
//! is optional so lean TypeScript-only builds can disable it; this module then
//! falls back to stubs that report Python support was not compiled in. Keeping
//! all Python glue here means the rest of the CLI never
//! names a `smelt-frontend-py` type and therefore compiles in both
//! configurations without scattered `#[cfg]` attributes.
//!
//! Enable the frontend with `cargo build --features python` (the default).

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::{Crate, FileId, ItemId, ModuleId};
#[cfg(feature = "python")]
use smelt_ts_model::AskedBy;

use crate::lowering::ManifestDiagnostic;
use crate::manifest::{ManifestImport, ManifestSource};

/// Cross-file Python module/package namespaces threaded between manifest entries.
pub(crate) type PyModuleNamespaces = HashMap<String, HashMap<String, ItemId>>;
/// The `Enum` classes of the Python modules threaded between manifest entries.
#[cfg(feature = "python")]
pub(crate) type PyEnumClasses = HashMap<String, smelt_frontend_py::EnumClass>;

/// Diagnostic code emitted when a Python source reaches a build without the frontend.
#[cfg(not(feature = "python"))]
const PYTHON_NOT_COMPILED_CODE: &str = "smelt::python-not-compiled";

/// User-facing message for TypeScript-only builds asked to handle Python.
#[cfg(not(feature = "python"))]
const PYTHON_NOT_COMPILED_MESSAGE: &str = "Python support is not compiled into this build of smelt. \
Reinstall from a source checkout with the `python` feature enabled \
(`cargo build --features python`); see the project README.";

// ---------------------------------------------------------------------------
// Feature enabled: real Python frontend.
// ---------------------------------------------------------------------------

/// Parses a Python file and dumps the Ruff AST for CLI debugging.
#[cfg(feature = "python")]
pub(crate) fn dump_ast(file: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write as _;

    let source = std::fs::read_to_string(file)?;
    let module = smelt_frontend_py::parse_module(&source, FileId(0)).map_err(|errors| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{}:\n{errors:#?}", std::path::Path::new(file).display()),
        )
    })?;
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{module:#?}")?;
    Ok(())
}

/// The classes of the whole program (`smelt_frontend_py::ProgramClasses`).
#[cfg(feature = "python")]
pub(crate) type PyProgramClasses = std::rc::Rc<smelt_frontend_py::ProgramClasses>;

#[cfg(feature = "python")]
pub(crate) use smelt_frontend_py::ProgramDecorators;

/// The name each Python module of `sources` is imported by, by its path.
#[cfg(feature = "python")]
pub(crate) fn module_names(
    sources: &[&ManifestSource],
) -> std::collections::BTreeMap<String, String> {
    // Python looks for the modules it imports beside the entry.
    let roots = sources
        .iter()
        .filter(|source| source.is_entry)
        .filter_map(|source| source.canonical.parent())
        .collect::<Vec<_>>();
    let named = sources.iter().filter_map(|source| {
        let name = roots
            .iter()
            .find_map(|root| smelt_frontend_py::imported_module_name(root, &source.canonical))?;
        Some((source.path.display().to_string(), name))
    });
    named.collect()
}

/// Reads the classes of the Python modules `sources` of the project in
/// `project_dir`, before any is lowered. `taken` are the names of the program's
/// TypeScript types. No container keeps the members of the classes `left_out`.
#[cfg(feature = "python")]
pub(crate) fn read_program_classes(
    sources: &[&ManifestSource],
    project_dir: &std::path::Path,
    taken: &HashSet<String>,
    left_out: &BTreeSet<String>,
) -> PyProgramClasses {
    let distinct = distinct_classes(sources, taken);
    let texts = sources
        .iter()
        .map(|source| {
            let path = source.path.display().to_string();
            let text = distinct.text_of(&path, &source.source).to_owned();
            (path, text)
        })
        .collect::<Vec<_>>();
    let decorators = decorators_of(sources, |source| {
        distinct.text_of(&source.path.display().to_string(), &source.source)
    });
    std::rc::Rc::new(
        smelt_frontend_py::ProgramClasses::read(texts.clone(), project_dir)
            .with_distinct_classes(distinct)
            .with_module_names(module_names(sources))
            .with_decorators(decorators)
            .with_kept_members(&texts, left_out),
    )
}

/// The classes whose instances some container of `program` keeps beside the type it is
/// declared with.
#[cfg(feature = "python")]
pub(crate) fn classes_in_containers(program: &PyProgramClasses) -> BTreeSet<String> {
    program.classes_in_containers().clone()
}

/// Gives each class of the Python modules `sources` a name no other one has,
/// nor a type of `taken`.
#[cfg(feature = "python")]
fn distinct_classes(
    sources: &[&ManifestSource],
    taken: &HashSet<String>,
) -> smelt_frontend_py::DistinctClasses {
    let names = module_names(sources);
    let modules = sources
        .iter()
        .map(|source| {
            let path = source.path.display().to_string();
            smelt_frontend_py::ProgramModule {
                name: names.get(&path).cloned(),
                path,
                source: &source.source,
            }
        })
        .collect::<Vec<_>>();
    smelt_frontend_py::DistinctClasses::of_program(&modules, taken)
}

/// Reads what the decorators of the Python modules `sources` may name.
#[cfg(feature = "python")]
pub(crate) fn program_decorators(sources: &[&ManifestSource]) -> ProgramDecorators {
    decorators_of(sources, |source| source.source.as_str())
}

/// [`program_decorators`], each source read as `text_of` gives it.
#[cfg(feature = "python")]
fn decorators_of<'source>(
    sources: &[&'source ManifestSource],
    text_of: impl Fn(&'source ManifestSource) -> &'source str,
) -> ProgramDecorators {
    let names = module_names(sources);
    ProgramDecorators::read(sources.iter().filter_map(|source| {
        let is_package = source
            .canonical
            .file_stem()
            .is_some_and(|stem| stem == "__init__");
        let name = names.get(&source.path.display().to_string())?;
        Some((name.clone(), is_package, text_of(source)))
    }))
}

/// Lowers one Python manifest entry, threading cross-file Python state through.
#[cfg(feature = "python")]
#[expect(
    clippy::too_many_arguments,
    reason = "threads the shared crate and cross-file Python state in and out of the frontend"
)]
pub(crate) fn lower_manifest_source(
    krate: Crate,
    module_namespaces: PyModuleNamespaces,
    enum_classes: PyEnumClasses,
    program_classes: &PyProgramClasses,
    source: &str,
    file_id: FileId,
    file_string: &str,
    specialization: Option<&smelt_specialize::SpecializationManifest>,
    is_entry: bool,
) -> (
    Crate,
    PyModuleNamespaces,
    PyEnumClasses,
    Result<ModuleId, Vec<ManifestDiagnostic>>,
) {
    let mut ctx = smelt_frontend_py::HirCtx {
        krate,
        module_namespaces,
        enum_classes,
        program_classes: std::rc::Rc::clone(program_classes),
    };
    let outcome = smelt_frontend_py::to_hir_with_options(
        source,
        file_id,
        file_string,
        &mut ctx,
        smelt_frontend_py::FrontendOptions {
            specialization,
            is_entry,
        },
    )
    .map_err(|errors| {
        crate::lowering::manifest_diagnostics(
            file_string,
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
    });
    (ctx.krate, ctx.module_namespaces, ctx.enum_classes, outcome)
}

/// The diagnostics of the Python functions of `sources` that only run for the
/// types they are called with and that nothing calls.
#[cfg(feature = "python")]
pub(crate) fn uncalled_definitions(
    program: &PyProgramClasses,
    sources: &[&ManifestSource],
    file_ids: &[FileId],
) -> Vec<ManifestDiagnostic> {
    let errors = program.uncalled_definitions();
    sources
        .iter()
        .zip(file_ids)
        .flat_map(|(source, file_id)| {
            let own = errors.iter().filter(|error| error.span.file == *file_id);
            crate::lowering::manifest_diagnostics(
                &source.path.display().to_string(),
                &source.source,
                own.map(|error| {
                    (
                        error.category,
                        error.code,
                        error.message.clone(),
                        Some(error.span.start),
                    )
                }),
            )
        })
        .collect()
}

/// Without the Python frontend there is no Python function.
#[cfg(not(feature = "python"))]
pub(crate) const fn uncalled_definitions(
    _program: &PyProgramClasses,
    _sources: &[&ManifestSource],
    _file_ids: &[FileId],
) -> Vec<ManifestDiagnostic> {
    Vec::new()
}

/// Finishes the classes of `krate` once every source is lowered; see
/// `smelt_frontend_py::finish_attribute_accessors`.
#[cfg(feature = "python")]
pub(crate) fn finish_attribute_accessors(krate: &mut Crate) {
    smelt_frontend_py::finish_attribute_accessors(krate);
}

/// Without the Python frontend no class has a Python property.
#[cfg(not(feature = "python"))]
pub(crate) const fn finish_attribute_accessors(_krate: &mut Crate) {}

/// Whether an absolute Python import of `module` can never name a project
/// file; see `smelt_frontend_py::is_unshadowable_module`.
#[cfg(feature = "python")]
pub(crate) fn is_unshadowable_module(module: &str) -> bool {
    smelt_frontend_py::is_unshadowable_module(module)
}

/// Scans Python `import module` and `from module import name` specifiers with Ruff AST.
#[cfg(feature = "python")]
pub(crate) fn scan_imports(source: &str) -> Result<Vec<ManifestImport>, String> {
    use smelt_frontend_py::ast::{
        Stmt, StmtImport, StmtImportFrom,
        visitor::{Visitor, walk_stmt},
    };

    /// Ruff AST visitor that records Python imports while preserving parser semantics.
    struct PythonImportVisitor {
        /// Import edges discovered while walking the Python AST.
        imports: Vec<ManifestImport>,
    }

    impl<'a> Visitor<'a> for PythonImportVisitor {
        /// Records import statements and walks nested bodies for dependency closure.
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "the AST visitor must delegate every non-import statement to Ruff's walker"
        )]
        fn visit_stmt(&mut self, stmt: &'a Stmt) {
            match stmt {
                Stmt::Import(import) => self.import_stmt(import),
                Stmt::ImportFrom(import) => self.import_from_stmt(import),
                _ => walk_stmt(self, stmt),
            }
        }
    }

    impl PythonImportVisitor {
        /// Adds one manifest import edge for every module in a Python `import` statement.
        fn import_stmt(&mut self, stmt: &StmtImport) {
            for alias in &stmt.names {
                self.imports.push(ManifestImport {
                    module: alias.name.as_str().to_owned(),
                    names: None,
                    python_relative_level: None,
                    type_only: false,
                    on_demand: false,
                    by: AskedBy::Import,
                });
            }
        }

        /// Adds the module edge from a Python `from ... import ...` statement.
        fn import_from_stmt(&mut self, stmt: &StmtImportFrom) {
            self.imports.push(ManifestImport {
                module: stmt
                    .module
                    .as_ref()
                    .map_or_else(String::new, |module| module.as_str().to_owned()),
                names: None,
                python_relative_level: (stmt.level > 0).then_some(stmt.level),
                type_only: false,
                on_demand: false,
                by: AskedBy::Import,
            });
        }
    }

    let module = smelt_frontend_py::parse_module(source, FileId(0)).map_err(|errors| {
        errors
            .into_iter()
            .map(|error| format!("{}: {}", error.code, error.message))
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    let mut visitor = PythonImportVisitor {
        imports: Vec::new(),
    };
    for stmt in &module.body {
        visitor.visit_stmt(stmt);
    }
    Ok(visitor.imports)
}

/// ty's verdict over the Python sources among `sources`, checked as one
/// program whose project directory is `project_dir`.
///
/// Errors and warnings are located in the text the build lowers; a check that
/// could not run (ty failed to open the program) vouches for nothing.
#[cfg(feature = "ty")]
pub(crate) fn check_sources(
    sources: &[&ManifestSource],
    project_dir: &std::path::Path,
    stubs: &crate::check_program::CrossLanguageStubs,
) -> crate::type_gate::LanguageCheck {
    use crate::lowering::{Severity, source_line_column};
    use crate::type_gate::LanguageCheck;
    use smelt_frontend_py::{CheckSeverity, CheckSource};

    let python = python_sources(sources);
    if python.is_empty() {
        return LanguageCheck::Absent;
    }
    let inputs = python
        .iter()
        .map(|source| CheckSource {
            path: &source.path,
            text: &source.source,
        })
        .collect::<Vec<_>>();
    let declared = stubs.python_declarations();
    let declarations = declared
        .iter()
        .map(|(path, text)| CheckSource { path, text })
        .collect::<Vec<_>>();
    let reported = match smelt_frontend_py::check_sources(&inputs, &declarations, project_dir) {
        Ok(reported) => reported,
        Err(error) => {
            return LanguageCheck::Unverified(format!(
                "ty could not check the Python sources: {error:#}"
            ));
        }
    };
    let diagnostics = reported
        .into_iter()
        .map(|diagnostic| {
            let located = python.iter().find(|source| source.path == diagnostic.path);
            let (line, column) = located
                .zip(diagnostic.offset)
                .and_then(|(source, offset)| source_line_column(&source.source, offset))
                .unzip();
            ManifestDiagnostic {
                file: diagnostic.path.display().to_string(),
                category: smelt_stdlib::DiagnosticCategory::TypeCheck,
                code: "smelt::py-check",
                message: format!("{}: {}", diagnostic.rule, diagnostic.message),
                line,
                column,
                severity: Some(match diagnostic.severity {
                    CheckSeverity::Error => Severity::Error,
                    CheckSeverity::Warning => Severity::Warning,
                }),
            }
        })
        .collect();
    LanguageCheck::Ran(diagnostics)
}

/// Without ty there is no Python checker: Python sources are unverified.
#[cfg(not(feature = "ty"))]
pub(crate) fn check_sources(
    sources: &[&ManifestSource],
    _project_dir: &std::path::Path,
    _stubs: &crate::check_program::CrossLanguageStubs,
) -> crate::type_gate::LanguageCheck {
    if python_sources(sources).is_empty() {
        return crate::type_gate::LanguageCheck::Absent;
    }
    crate::type_gate::LanguageCheck::Unverified(
        "this smelt was built without the Python checker (feature `ty`)".to_owned(),
    )
}

/// The Python sources (modules and stubs) among `sources`.
fn python_sources<'source>(sources: &[&'source ManifestSource]) -> Vec<&'source ManifestSource> {
    sources
        .iter()
        .copied()
        .filter(|source| {
            matches!(
                source.lang,
                crate::source_files::SourceLang::Python
                    | crate::source_files::SourceLang::PythonDeclaration
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Feature disabled: TypeScript-only build stubs.
// ---------------------------------------------------------------------------

/// Reports that Python support was not compiled into this build.
#[cfg(not(feature = "python"))]
pub(crate) fn dump_ast(_file: &str) -> Result<(), Box<dyn std::error::Error>> {
    Err(PYTHON_NOT_COMPILED_MESSAGE.into())
}

/// Without the Python frontend no Python enum is read: this stays empty.
#[cfg(not(feature = "python"))]
pub(crate) type PyEnumClasses = HashMap<String, String>;

/// Without the Python frontend no Python class is read.
#[cfg(not(feature = "python"))]
pub(crate) type PyProgramClasses = std::rc::Rc<()>;

/// Without the Python frontend no Python module has a name.
#[cfg(not(feature = "python"))]
pub(crate) const fn module_names(
    _sources: &[&ManifestSource],
) -> std::collections::BTreeMap<String, String> {
    std::collections::BTreeMap::new()
}

/// Without the Python frontend no decorator lowers as ordinary code.
#[cfg(not(feature = "python"))]
pub(crate) struct ProgramDecorators;

#[cfg(not(feature = "python"))]
impl ProgramDecorators {
    /// `source` as it is.
    #[expect(clippy::unused_self, reason = "the signature is the frontend's")]
    pub(crate) fn without_typed(&self, _name: Option<&str>, source: &str) -> String {
        source.to_owned()
    }
}

/// Without the Python frontend no decorator is read.
#[cfg(not(feature = "python"))]
pub(crate) const fn program_decorators(_sources: &[&ManifestSource]) -> ProgramDecorators {
    ProgramDecorators
}

/// Without the Python frontend no Python class is read.
#[cfg(not(feature = "python"))]
pub(crate) fn read_program_classes(
    _sources: &[&ManifestSource],
    _project_dir: &std::path::Path,
    _taken: &HashSet<String>,
    _left_out: &BTreeSet<String>,
) -> PyProgramClasses {
    std::rc::Rc::default()
}

/// Without the Python frontend no container keeps a class.
#[cfg(not(feature = "python"))]
pub(crate) const fn classes_in_containers(_program: &PyProgramClasses) -> BTreeSet<String> {
    BTreeSet::new()
}

/// Returns the Python state unchanged with a "not compiled in" diagnostic.
#[cfg(not(feature = "python"))]
#[expect(
    clippy::too_many_arguments,
    reason = "mirrors the feature-enabled `lower_manifest_source` signature"
)]
pub(crate) fn lower_manifest_source(
    krate: Crate,
    module_namespaces: PyModuleNamespaces,
    enum_classes: PyEnumClasses,
    _program_classes: &PyProgramClasses,
    _source: &str,
    _file_id: FileId,
    file_string: &str,
    _specialization: Option<&smelt_specialize::SpecializationManifest>,
    _is_entry: bool,
) -> (
    Crate,
    PyModuleNamespaces,
    PyEnumClasses,
    Result<ModuleId, Vec<ManifestDiagnostic>>,
) {
    let diagnostics = vec![ManifestDiagnostic {
        file: file_string.to_owned(),
        category: smelt_stdlib::DiagnosticCategory::Internal,
        code: PYTHON_NOT_COMPILED_CODE,
        message: PYTHON_NOT_COMPILED_MESSAGE.to_owned(),
        line: None,
        column: None,
        severity: None,
    }];
    (krate, module_namespaces, enum_classes, Err(diagnostics))
}

/// Without the Python frontend no Python import is resolved at all.
#[cfg(not(feature = "python"))]
pub(crate) const fn is_unshadowable_module(_module: &str) -> bool {
    false
}

/// Reports that Python support was not compiled into this build.
#[cfg(not(feature = "python"))]
pub(crate) fn scan_imports(_source: &str) -> Result<Vec<ManifestImport>, String> {
    Err(PYTHON_NOT_COMPILED_MESSAGE.to_owned())
}
