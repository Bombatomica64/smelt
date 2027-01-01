//! Optional `ty`-backed type resolution seam for the Python frontend.
//!
//! Python functions may omit type annotations; resolvable cases take the type
//! inferred by Astral's `ty` (see `smelt-py-types`). Because the `ty` dependency
//! tree is heavy, that resolution lives behind the crate's optional `ty` feature.
//!
//! This module is the single seam between the lowering walk and `ty`. It
//! exposes one type, [`ResolvedTypes`], with the same public surface in both
//! build configurations:
//!
//! * With `--features ty`, it wraps `smelt_py_types::ResolvedModuleTypes` and
//!   answers return/parameter type queries keyed by AST byte offset.
//! * Without the feature, it is a zero-sized stub whose queries always return
//!   `None`, so the frontend falls back to its annotation-based lowering and
//!   the original "must have an explicit ... annotation" errors still fire.
//!
//! Keeping the `#[cfg]` split here means the lowering call sites are written
//! once, against a stable API, regardless of whether `ty` is compiled in.
#![allow(
    clippy::redundant_pub_crate,
    reason = "the crate root exposes this seam to the lowering builder"
)]

use ruff_text_size::{TextRange, TextSize};

/// Types resolved by `ty` for the module currently being lowered.
///
/// Lookups are keyed by the source byte offset of the AST node the frontend is
/// visiting (a function-definition start for a return type, a parameter start
/// for a parameter type). Both accessors return the resolved type as a
/// canonical Python type *spelling* (e.g. `"int"`, `"list[int]"`,
/// `"str | None"`) that the frontend re-parses through its annotation lowering.
#[derive(Debug, Clone, Default)]
pub(crate) struct ResolvedTypes {
    /// `ty`'s resolved module types, or `None` if resolution was skipped/failed.
    #[cfg(feature = "ty")]
    inner: Option<smelt_py_types::ResolvedModuleTypes>,
}

impl ResolvedTypes {
    /// Resolve every function/method return and parameter type in `source`
    /// via `ty`.
    ///
    /// `stem` is the file stem used for `ty`'s temporary module (only affects
    /// `ty`'s module naming, not lookup keys). If `ty` fails to run over the
    /// source, resolution is silently skipped and every later query returns
    /// `None`, so lowering falls back to annotations.
    ///
    /// Without the `ty` feature this is a no-op returning a resolver that
    /// resolves nothing (`Self::default()`).
    #[must_use]
    pub(crate) fn resolve(source: &str, stem: &str) -> Self {
        #[cfg(feature = "ty")]
        {
            let inner = smelt_py_types::resolve_module_types(source, stem).ok();
            Self { inner }
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (source, stem);
            Self::default()
        }
    }

    /// Resolve the modules of the program in `project` together, each by its path
    /// and its source, so that what one imports from another has its type. Empty
    /// when `ty` fails, or without the `ty` feature.
    #[must_use]
    pub(crate) fn of_program(modules: &[(String, String)], project: &std::path::Path) -> Vec<Self> {
        #[cfg(feature = "ty")]
        {
            let sources = modules
                .iter()
                .map(|(path, text)| smelt_py_types::CheckSource {
                    path: std::path::Path::new(path),
                    text,
                })
                .collect::<Vec<_>>();
            smelt_py_types::resolve_program_types(&sources, project).map_or_else(
                |_| Vec::new(),
                |found| {
                    found
                        .into_iter()
                        .map(|inner| Self { inner: Some(inner) })
                        .collect()
                },
            )
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (modules, project);
            Vec::new()
        }
    }

    /// Return the `ty`-resolved return-type spelling for the function whose
    /// definition starts at `offset`, if any.
    ///
    /// `offset` is converted to a plain `u32` before crossing into
    /// `smelt_py_types`, keeping Ruff implementation types out of the boundary.
    /// See [`ResolvedTypes`] docs.
    #[must_use]
    pub(crate) fn return_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner.as_ref()?.return_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }

    /// The type that the call at `range` answers, one of a function whose type says that
    /// and not what it takes (`Callable[..., R]`).
    #[must_use]
    pub(crate) fn open_answer_at(&self, range: TextRange) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()
                .and_then(|inner| inner.open_answer_at(range))
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, range);
            None
        }
    }

    /// Whether the module asks a value with no type of its own for the attribute `name`.
    #[must_use]
    pub(crate) fn asks_untyped_for(&self, name: &str) -> bool {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()
                .is_some_and(|types| types.untyped_attributes().contains(name))
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, name);
            false
        }
    }

    /// Whether the module asks for the attribute `name` of the operand of an `__eq__` that it has no type for.
    #[must_use]
    pub(crate) fn compares_untyped_by(&self, name: &str) -> bool {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()
                .is_some_and(|types| types.compared_attributes().contains(name))
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, name);
            false
        }
    }

    /// Whether the module compares instances of the generic class `name` with others at other type
    /// arguments, or values that may be such.
    #[must_use]
    pub(crate) fn compares_apart(&self, name: &str) -> bool {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()
                .is_some_and(|types| types.compares_apart(name))
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, name);
            false
        }
    }

    /// Whether the module may ask for the attribute `name` of an instance of the generic class
    /// `class` that it finds in a value of no type.
    #[must_use]
    pub(crate) fn asks_generic(&self, class: &str, name: &str) -> bool {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()
                .is_some_and(|types| types.asks_generic(class, name))
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, class, name);
            false
        }
    }

    /// Return the spellings of the types that reach what the annotation at `offset`,
    /// an abstract collection, annotates; none where one is not known.
    #[must_use]
    pub(crate) fn slot_types_at(&self, offset: TextSize) -> &[String] {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()
                .map_or(&[], |inner| inner.slot_types_at(offset.to_u32()))
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            &[]
        }
    }

    /// Return the `ty`-resolved parameter-type spelling for the parameter whose
    /// declaration starts at `offset`, if any.
    ///
    /// `offset` is converted to a plain `u32` before crossing into
    /// `smelt_py_types`; see [`Self::return_type_at`] for why.
    #[must_use]
    pub(crate) fn param_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner.as_ref()?.param_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }

    /// Return the `ty`-resolved type spelling of the value of the module-level
    /// `NAME = value` statement that starts at `offset`, if any.
    #[must_use]
    pub(crate) fn module_binding_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner.as_ref()?.module_binding_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }

    /// Return the `ty`-resolved type spelling of what the attribute target at
    /// `offset` is given (`self.name = value`), if any.
    #[must_use]
    pub(crate) fn attribute_store_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()?
                .attribute_store_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }

    /// Return the `ty`-resolved type spelling of the item of a display that
    /// starts at `offset`, if it is neither a literal nor another display.
    #[must_use]
    pub(crate) fn display_item_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner.as_ref()?.display_item_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }

    /// Return the `ty`-resolved type spelling of the object whose attribute, a
    /// container that is given something, has its name at `offset`.
    #[must_use]
    pub(crate) fn attribute_owner_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()?
                .attribute_owner_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }

    /// Return the `ty`-resolved type spelling of the dict display that starts at
    /// `offset`, if any: that of the slot it is written in where it fits there.
    #[must_use]
    pub(crate) fn dict_display_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner.as_ref()?.dict_display_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }

    /// Return the `ty`-resolved type spelling of the object that a call made
    /// with keywords calls, or whose member it calls, if any. The arguments
    /// start at `offset`.
    #[must_use]
    pub(crate) fn keyword_receiver_type_at(&self, offset: TextSize) -> Option<&str> {
        #[cfg(feature = "ty")]
        {
            self.inner
                .as_ref()?
                .keyword_receiver_type_at(offset.to_u32())
        }
        #[cfg(not(feature = "ty"))]
        {
            let _ = (self, offset);
            None
        }
    }
}
