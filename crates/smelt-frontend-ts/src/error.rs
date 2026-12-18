//! Diagnostic types for TypeScript frontend lowering.

use smelt_hir::Span;
use smelt_stdlib::{DiagnosticCategory, is_javascript_global_builtin};

/// Error type for Smelt TypeScript frontend.
///
/// Contains diagnostic information about parse or lowering errors. The `code`
/// is a stable per-site identifier; the `category` is the coarse machine bucket
/// (see [`DiagnosticCategory`]) decided where the error is raised, so tooling
/// can group failures without parsing `message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmeltError {
    /// Error code identifying the error type.
    pub code: &'static str,
    /// Coarse classification used by reports and tooling.
    pub category: DiagnosticCategory,
    /// Source location of the error.
    pub span: Span,
    /// Human-readable error message.
    pub message: String,
    /// Optional note with additional context.
    pub note: Option<String>,
}

impl SmeltError {
    /// Create a diagnostic for decorated source lowered without its manifest.
    pub(crate) fn specialization_required(span: Span, definition: &str) -> Self {
        Self {
            code: "smelt::specialization-required",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!(
                "definition-time metaprogramming for '{definition}' requires host-runtime specialization"
            ),
            note: Some(
                "Run the specialization pipeline before lowering this TypeScript module."
                    .to_owned(),
            ),
        }
    }

    /// Create a diagnostic for manifest behavior that cannot map to source.
    pub(crate) fn native_specialization_adapter_required(
        span: Span,
        adapter: &str,
        detail: &str,
    ) -> Self {
        Self {
            code: "smelt::native-specialization-adapter-required",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!("native specialization adapter '{adapter}' is required: {detail}"),
            note: Some(
                "Install an exact versioned adapter or replace the opaque definition-time behavior with source-defined code."
                    .to_owned(),
            ),
        }
    }

    /// Create a diagnostic for an overloaded call lowered without the
    /// TypeScript checker's facts, which alone say which overload it resolves
    /// to. The transpiler always has them; a caller that lowers without them
    /// tells this apart from an unsupported construct by its code.
    pub(crate) fn checker_facts_required(span: Span, name: &str) -> Self {
        Self {
            code: Self::CHECKER_FACTS_REQUIRED,
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: format!(
                "a call of the overloaded `{name}` needs the TypeScript checker's facts"
            ),
            note: Some(
                "Lower the module with the checker's facts (`FrontendOptions::ts_facts`)."
                    .to_owned(),
            ),
        }
    }

    /// The code of [`Self::checker_facts_required`].
    pub const CHECKER_FACTS_REQUIRED: &'static str = "smelt::checker-facts-required";

    /// Create an unsupported TypeScript feature error (an unimplemented
    /// lowering). This is the default for constructs Smelt cannot yet emit.
    pub(crate) fn unsupported(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::unsupported-ts",
            category: DiagnosticCategory::UnsupportedLowering,
            span,
            message: message.into(),
            note: None,
        }
    }

    /// Create a diagnostic for a broken invariant of the lowering itself: a bug
    /// in Smelt, never something the source can fix.
    pub(crate) fn internal(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::internal",
            category: DiagnosticCategory::Internal,
            span,
            message: message.into(),
            note: Some("This is a bug in Smelt; please report it with the program.".to_owned()),
        }
    }

    /// Create a diagnostic for source the TypeScript checker rejects, met
    /// where lowering would otherwise rely on the checker having rejected it.
    ///
    /// Categorized [`DiagnosticCategory::TypeConstraint`]: the fix is in the
    /// source. See [`crate::SourceTrust`].
    pub(crate) fn ill_typed(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::ill-typed-source",
            category: DiagnosticCategory::TypeConstraint,
            span,
            message: message.into(),
            note: Some(
                "TypeScript rejects this program; Smelt lowers it only because type errors were allowed."
                    .to_owned(),
            ),
        }
    }

    /// Create the refusal of a read that can find a binding `undefined` where
    /// the read's type does not admit `undefined`: a hoisted `var` read
    /// before its declaration runs, a `let x: T;` read before it is assigned.
    ///
    /// JavaScript hands such a read `undefined`. Rust has no value of `ty` to
    /// stand for it, and any value Smelt put there would be invented, so the
    /// program is refused (`docs/null-and-undefined.md`).
    pub(crate) fn absent_read(
        span: Span,
        name: &str,
        (line, column): (usize, usize),
    ) -> Self {
        Self {
            code: "smelt::absent-read",
            category: DiagnosticCategory::TypeConstraint,
            span,
            message: format!(
                "`{name}` (declared at line {line}, column {column}) can be read here before \
                 it is assigned: the read finds `undefined`, which the type it is read at does \
                 not admit"
            ),
            note: Some(format!(
                "Assign `{name}` before anything that reads it can run, or give it a type that \
                 admits `undefined` (`T | undefined`)."
            )),
        }
    }

    /// Create a parse error.
    pub(crate) fn parse(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::parse-error",
            category: DiagnosticCategory::Parse,
            span,
            message: message.into(),
            note: None,
        }
    }

    /// Create a diagnostic for a reference to a recognized-but-unimplemented
    /// JS/TS builtin (categorized [`DiagnosticCategory::MissingStdlib`]).
    pub(crate) fn missing_stdlib(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::unsupported-ts",
            category: DiagnosticCategory::MissingStdlib,
            span,
            message: message.into(),
            note: None,
        }
    }

    /// Create a diagnostic for a name that resolves to nothing known
    /// (categorized [`DiagnosticCategory::UnresolvedReference`]).
    pub(crate) fn unresolved(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: "smelt::unsupported-ts",
            category: DiagnosticCategory::UnresolvedReference,
            span,
            message: message.into(),
            note: None,
        }
    }

    /// Create a diagnostic for an unresolved name, classified by whether the
    /// name is a recognized builtin (missing stdlib) or unknown (unresolved).
    pub(crate) fn for_unresolved_name(span: Span, name: &str, message: impl Into<String>) -> Self {
        if is_javascript_global_builtin(name) {
            Self::missing_stdlib(span, message)
        } else {
            Self::unresolved(span, message)
        }
    }
}
