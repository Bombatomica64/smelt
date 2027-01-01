//! Python frontend: source → Ruff AST → smelt HIR.
//!
//! Mirrors the structure of `smelt-frontend-ts`. Parsing is handled by
//! Astral's `ruff_python_parser`; lowering walks `ruff_python_ast` nodes and
//! produces nodes in `smelt-hir`.
//!
//! ## Design notes
//! * Type annotations in Python are `Expr` nodes in annotation position (not a
//!   separate grammar), so `annotation_to_hir` pattern-matches on `Expr` shape.
//! * `print(...)` is mapped to the same `CONSOLE_LOG_SYMBOL` item as TS's
//!   `console.log(...)` — both compile down to `println!` in codegen.
//! * Local declarations: an annotated assignment (`x: int = 5`) declares a
//!   local at its annotated type; a bare assignment (`x = 5`) to an undeclared
//!   name declares a new local typed from its value, and to an already-declared
//!   local is an ordinary assignment. Function params and return types must have explicit
//!   type hints when the `ty` feature is disabled; with `ty` enabled, missing
//!   parameter and return types are resolved where `ty` can.

#![cfg_attr(not(test), deny(clippy::iter_over_hash_type))]
#![expect(
    clippy::many_single_char_names,
    reason = "Ruff AST pattern matches often use source-language single-letter names"
)]
#![expect(
    clippy::unnested_or_patterns,
    reason = "Python type-name matching is kept compact for readability"
)]
#![expect(
    clippy::too_many_lines,
    reason = "Python lowering is still organized around large AST match functions"
)]
#![expect(
    clippy::explicit_iter_loop,
    reason = "Ruff AST containers are iterated explicitly for clarity"
)]
#![expect(
    clippy::redundant_closure_for_method_calls,
    reason = "identifier conversion closures document the projected value"
)]
#![expect(
    clippy::unnecessary_wraps,
    reason = "lowering helpers keep Result signatures to match adjacent fallible helpers"
)]
#![expect(
    clippy::match_same_arms,
    reason = "separate Python AST variants are kept visible in match statements"
)]
#![expect(
    clippy::missing_const_for_fn,
    reason = "utility const qualification will be handled after behavior cleanup"
)]
#![expect(
    clippy::type_complexity,
    reason = "Ruff AST type shapes will be wrapped by local aliases in a later cleanup"
)]
#![cfg_attr(
    test,
    expect(
        clippy::needless_raw_string_hashes,
        reason = "Python test fixtures use a consistent raw string form"
    )
)]
#![expect(
    clippy::exhaustive_structs,
    reason = "frontend diagnostics and contexts are constructed directly by workspace callers"
)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ruff AST fallback arms intentionally group unsupported syntax for diagnostics"
)]
#![expect(
    clippy::indexing_slicing,
    reason = "range conversion indexes validated source offsets from Ruff spans"
)]
pub use distinct_classes::{DistinctClasses, ProgramModule};
pub use ruff_python_ast as ast;
/// Whether an absolute `import module` names a standard-library module no
/// local file can shadow: a module built into the interpreter (`math`,
/// `sys`, …) or `types`.
///
/// `CPython` imports these from the interpreter whatever is on `sys.path`, and
/// ty resolves them the same way, so Smelt's import resolution must not turn
/// such an import into one of the project's files. The rule and the version
/// it is decided for are ty's (`ty_module_resolver`), so the two agree.
#[must_use]
pub fn is_unshadowable_module(module: &str) -> bool {
    let top = module.split('.').next().unwrap_or(module);
    let minor = ruff_python_ast::PythonVersion::default().minor;
    top == "types" || ruff_python_stdlib::sys::is_builtin_module(minor, top)
}

pub use attribute_accessors::finish_attribute_accessors;
pub use enum_class::EnumClass;
/// Whole-program checking with ty, for the build's type gate.
#[cfg(feature = "ty")]
pub use lowering::{ProgramClasses, ProgramDecorators, imported_module_name};
pub use smelt_py_types::{CheckDiagnostic, CheckSeverity, CheckSource, check_sources};

use std::path::Path;

use helpers::range_to_span;
use lowering::ModuleBuilder;
use ruff_python_ast::{Mod, ModModule};
use ruff_python_parser::{Mode, ParseOptions, parse};
use smelt_hir::marks::ParallelMark;
use smelt_hir::{Crate as HirCrate, FileId, Language, Module, ModuleId, SourceFile, Span};
use smelt_stdlib::DiagnosticCategory;

// ---------------------------------------------------------------------------
// Public API — kept in lockstep with smelt-frontend-ts.
// ---------------------------------------------------------------------------

/// Diagnostic produced by parsing or lowering.
///
/// The `code` is a stable per-site identifier; the `category` is the coarse
/// machine bucket (see [`DiagnosticCategory`]) decided where the error is
/// raised, so tooling can group failures without parsing `message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmeltError {
    /// Stable diagnostic code.
    pub code: &'static str,
    /// Coarse classification used by reports and tooling.
    pub category: DiagnosticCategory,
    /// Source range the diagnostic refers to.
    pub span: Span,
    /// Human-readable message.
    pub message: String,
    /// Optional secondary note.
    pub note: Option<String>,
}

impl SmeltError {
    /// Error emitted when definition-time behavior has no materialized manifest.
    pub(crate) fn specialization_required(span: Span, definition: &str) -> Self {
        Self {
            code: "smelt::specialization-required",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!(
                "definition-time metaprogramming for '{definition}' requires host-runtime specialization"
            ),
            note: Some(
                "Run the manifest-aware compiler pipeline; frontend entry points never launch CPython."
                    .to_owned(),
            ),
        }
    }

    /// Error emitted when a manifest requires an unavailable native adapter.
    pub(crate) fn native_specialization_adapter_required(
        span: Span,
        adapter_id: &str,
        reason: &str,
    ) -> Self {
        Self {
            code: "smelt::native-specialization-adapter-required",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!("native specialization adapter '{adapter_id}' is required: {reason}"),
            note: Some(
                "Install an exact versioned adapter or replace the opaque definition-time behavior with source-defined code."
                    .to_owned(),
            ),
        }
    }

    /// Error emitted when host materialization disagrees with source typing.
    pub(crate) fn specialization_type_mismatch(
        span: Span,
        definition: &str,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            code: "smelt::specialization-type-mismatch",
            category: DiagnosticCategory::TypeConstraint,
            span,
            message: format!(
                "specialization manifest type mismatch for '{definition}': {}",
                detail.into()
            ),
            note: Some(
                "Regenerate specialization after strict source type checking and cache invalidation."
                    .to_owned(),
            ),
        }
    }

    /// This diagnostic at `span` when it carries no position of its own.
    ///
    /// A type helper that only sees types (`field_type`, `index_type`) reports
    /// at the empty span at offset 0, which a reader would see as line 1,
    /// column 1. The expression that called it knows where it is; this puts the
    /// diagnostic there, and leaves one that already has a position alone.
    #[must_use]
    pub(crate) fn at_if_unplaced(mut self, span: Span) -> Self {
        if self.span.start == 0 && self.span.end == 0 {
            self.span = span;
        }
        self
    }

    /// A failure that only follows from an earlier one: a use of a definition
    /// whose own lowering failed and was already reported. It still fails the
    /// module, but is not reported again.
    pub(crate) fn cascade(span: Span, name: &str) -> Self {
        Self {
            code: "smelt::cascade",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!("`{name}` failed to lower (reported above)"),
            note: None,
        }
    }

    /// Whether this is a [`Self::cascade`] of an earlier failure.
    pub(crate) fn is_cascade(&self) -> bool {
        self.code == "smelt::cascade"
    }

    /// Create an "unsupported construct" error (an unimplemented lowering).
    pub(crate) fn unsupported(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::unsupported-py",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: message.into(),
            note: None,
        }
    }

    /// Create a diagnostic for source that violates Smelt's typed-subset
    /// requirements (categorized [`DiagnosticCategory::TypeConstraint`]), e.g.
    /// a missing required type annotation. The fix is in the source.
    pub(crate) fn type_constraint(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::unsupported-py",
            category: DiagnosticCategory::TypeConstraint,
            span,
            message: message.into(),
            note: None,
        }
    }

    /// Create a parse error.
    fn parse(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::parse-error-py",
            category: DiagnosticCategory::Parse,
            span,
            message: message.into(),
            note: None,
        }
    }

    /// Error for metaclass usage, which is not supported.
    pub(crate) fn no_metaclass(span: Span, class_name: &str) -> Self {
        Self {
            code: "smelt::no-metaclass",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!("class '{class_name}': metaclasses are not supported"),
            note: Some(
                "smelt does not support runtime metaclass customisation. \
                 Refactor to use plain class inheritance or a decorator."
                    .to_owned(),
            ),
        }
    }

    /// Error for a class whose base is a framework class Smelt cannot express
    /// (`package_shims`): its metaclass or descriptor protocol has no HIR form.
    pub(crate) fn unsupported_framework_base(
        span: Span,
        class_name: &str,
        base: &package_shims::UnsupportedFrameworkBase,
    ) -> Self {
        Self {
            code: "smelt::unsupported-framework-base",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!(
                "class '{class_name}' inherits from `{}` — {} is not supported",
                base.qualified_name, base.framework
            ),
            note: Some(base.reason.to_owned()),
        }
    }

    /// Error for a multiple-inheritance class outside what
    /// `docs/design/python-multiple-inheritance.md` supports; `reason` says
    /// which rule it breaks.
    pub(crate) fn no_multiple_inheritance(span: Span, class_name: &str, reason: &str) -> Self {
        Self {
            code: "smelt::no-multiple-inheritance",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!("class '{class_name}': multiple inheritance {reason}"),
            note: Some(
                "smelt supports several bases when every base is a non-generic, \
                 non-exception class of the same module."
                    .to_owned(),
            ),
        }
    }

    /// Error for an unsupported class decorator.
    pub(crate) fn unsupported_decorator(span: Span, class_name: &str, decorator: &str) -> Self {
        Self {
            code: "smelt::unsupported-py",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!("class '{class_name}': decorator '@{decorator}' is not supported"),
            note: Some(
                "Only 'dataclasses.dataclass' is allowed on classes, however it is imported."
                    .to_owned(),
            ),
        }
    }

    /// Error for a definition-time name whose meaning depends on control flow.
    ///
    /// `spelled` is the source spelling (`Protocol`, `abc.ABC`) and
    /// `candidates` lists what the reaching bindings denote. Raised only when
    /// one of them is a standard-library definition the frontend models, so
    /// the class would lower differently depending on which binding runs.
    pub(crate) fn ambiguous_binding(
        span: Span,
        owner: &str,
        spelled: &str,
        candidates: &str,
    ) -> Self {
        Self {
            code: "smelt::ambiguous-binding",
            category: DiagnosticCategory::TypeConstraint,
            span,
            message: format!(
                "{owner}: '{spelled}' may denote {candidates}, depending on which binding runs"
            ),
            note: Some(
                "Bind the name with one unconditional import (for example \
                 `from abc import ABC`) so its meaning is known before the program runs."
                    .to_owned(),
            ),
        }
    }
}

/// Options for pure Python frontend lowering.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrontendOptions<'manifest> {
    /// Optional build-time specialization manifest.
    pub specialization: Option<&'manifest smelt_specialize::SpecializationManifest>,
    /// Whether the module is the program's entry, which Python runs as
    /// `__main__`: its `__name__` reads `"__main__"`, so an
    /// `if __name__ == "__main__":` guard runs. Any other module reads its own
    /// module name, as an imported module does.
    pub is_entry: bool,
}

/// The name of the next record of command line options in `krate`.
fn options_record(krate: &HirCrate) -> String {
    let names = krate.items.iter().filter_map(|item| match item {
        smelt_hir::Item::Class(class) => krate.symbols.get(class.name),
        _ => None,
    });
    let made = names
        .filter(|name| name.starts_with(command_line::RECORD))
        .count();
    if made == 0 {
        command_line::RECORD.to_owned()
    } else {
        format!("{}{made}", command_line::RECORD)
    }
}

/// Reusable lowering context — one per crate, shared across files.
#[derive(Debug)]
pub struct HirCtx {
    /// The crate being assembled.
    pub krate: HirCrate,
    /// Module/package namespace exports visible to later files.
    pub module_namespaces:
        std::collections::HashMap<String, std::collections::HashMap<String, smelt_hir::ItemId>>,
    /// The `Enum` and `IntEnum` classes of the files lowered so far, by name.
    pub enum_classes: std::collections::HashMap<String, EnumClass>,
    /// The classes of the whole program, read before its first file is
    /// lowered; empty for a file lowered by itself.
    pub program_classes: std::rc::Rc<ProgramClasses>,
}

impl HirCtx {
    /// Create an empty context.
    #[must_use]
    pub fn new() -> Self {
        Self {
            krate: HirCrate::new(),
            module_namespaces: std::collections::HashMap::new(),
            enum_classes: std::collections::HashMap::new(),
            program_classes: std::rc::Rc::default(),
        }
    }
}

impl Default for HirCtx {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse `source` and return the raw Ruff [`ModModule`] AST.
///
/// Useful for debugging or tooling that only needs the parse tree.
///
/// # Errors
/// Returns `Err` if the source has any syntax errors.
pub fn parse_module(source: &str, file_id: FileId) -> Result<ModModule, Vec<SmeltError>> {
    parse_marked_module(source, file_id).map(|(module, _)| module)
}

/// [`parse_module`], with the marks `@parallel` in its comments.
fn parse_marked_module(
    source: &str,
    file_id: FileId,
) -> Result<(ModModule, Vec<ParallelMark>), Vec<SmeltError>> {
    let parsed = parse(source, ParseOptions::from(Mode::Module)).map_err(|err| {
        vec![SmeltError::parse(
            range_to_span(file_id, err.location),
            err.to_string(),
        )]
    })?;

    if !parsed.errors().is_empty() {
        return Err(parsed
            .errors()
            .iter()
            .map(|err| SmeltError::parse(range_to_span(file_id, err.location), err.to_string()))
            .collect());
    }

    let marks = match parsed.syntax() {
        Mod::Module(module) => parallel_marks::read(&parsed, &module.body, source, file_id),
        Mod::Expression(_) => Vec::new(),
    };
    match parsed.into_syntax() {
        Mod::Module(m) => Ok((m, marks)),
        Mod::Expression(_) => Err(vec![SmeltError::parse(
            Span::new(file_id, 0, 0),
            "expected a module, got a bare expression",
        )]),
    }
}

/// Parse `source` as a Python module and lower it to HIR.
///
/// # Errors
/// Returns `Err` for parse errors or unsupported Python constructs.
pub fn to_hir(
    source: &str,
    file_id: FileId,
    ctx: &mut HirCtx,
) -> Result<ModuleId, Vec<SmeltError>> {
    to_hir_with_options(source, file_id, "", ctx, FrontendOptions::default())
}

/// Parse `source` from `path` as a Python module and lower it to HIR.
///
/// # Errors
/// Returns `Err` for parse errors or unsupported Python constructs.
pub fn to_hir_with_path(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
) -> Result<ModuleId, Vec<SmeltError>> {
    to_hir_with_options(source, file_id, path, ctx, FrontendOptions::default())
}

/// Parse `source` from `path` and lower it with frontend options.
///
/// # Errors
/// Returns `Err` for parse errors, missing required specialization, invalid
/// materialization, or unsupported Python constructs.
pub fn to_hir_with_options(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
    options: FrontendOptions<'_>,
) -> Result<ModuleId, Vec<SmeltError>> {
    if is_generated_stub_file(path, source) {
        return Ok(ctx.krate.push_module(Module::new(
            "main",
            SourceFile {
                path: path.to_owned(),
                language: Language::Python,
                file: file_id,
            },
        )));
    }
    let program = std::rc::Rc::clone(&ctx.program_classes);
    let distinct = program.distinct_classes();
    let text = distinct.text_of(path, source);
    let (mut module_ast, marks) = parse_marked_module(text, file_id)?;
    ctx.krate.parallel_marks.extend(marks);
    chained_assignment::split(&mut module_ast.body);
    second_names::resolve(&mut module_ast.body);
    command_line::declare(&mut module_ast.body, &options_record(&ctx.krate));
    exits::raise(&mut module_ast.body);
    dict_slots::declare_held_classes(&mut module_ast.body);
    let specialization = lowering::specialization_for_path(path, text, options.specialization);
    // Resolve Python types via `ty` (no-op unless the `ty` feature is enabled).
    // The stem only names `ty`'s temporary module; lookups are keyed by offset.
    let stem = Path::new(path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("smelt_module");
    let resolved_types = program
        .types_of(path, text)
        .unwrap_or_else(|| ty_resolve::ResolvedTypes::resolve(text, stem));
    let analysis = lowering::ModuleAnalysis::new(resolved_types, &module_ast);
    let mut builder = ModuleBuilder::new(file_id, path.to_owned(), ctx, specialization, analysis);
    builder.read_from(distinct.changed_text(path, source).cloned());
    builder
        .module(&module_ast, options.is_entry)
        .map_err(|errors| {
            let shown = errors.into_iter().map(|mut error| {
                if let Some(message) = distinct.shown_message(&error.message) {
                    error.message = message;
                }
                error
            });
            shown.collect()
        })
}

/// Return whether a Python stub file was generated by Smelt itself.
fn is_generated_stub_file(path: &str, source: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pyi"))
        && source.starts_with(smelt_hir::PY_STUB_HEADER)
}

pub(crate) mod attribute_accessors;
mod chained_assignment;
mod command_line;
mod dict_slots;
pub(crate) mod distinct_classes;
mod docstring;
pub(crate) mod enum_class;
mod exits;
pub(crate) mod helpers;
pub(crate) mod kept_members;
pub(crate) mod lowering;
pub(crate) mod name_resolution;
pub(crate) mod package_shims;
mod parallel_marks;
pub(crate) mod param_bounds;
pub(crate) mod protocol_accessors;
mod second_names;
pub mod stub;
#[doc(hidden)]
pub mod test_support;
pub(crate) mod ty_resolve;

#[cfg(test)]
mod tests;
