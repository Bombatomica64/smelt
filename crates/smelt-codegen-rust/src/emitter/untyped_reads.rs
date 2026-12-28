//! What reading a value back from its untyped form has to know of the program.
//!
//! A `Set<(state: S) => void>` or a `Map<string, () => void>` holds a function
//! type no `SmeltFromUnknown` is written for, so its elements are converted where
//! the container is, by closures that can name a type parameter such as `S`. That
//! costs text only in a program that has one.

use smelt_hir::Type;
use smelt_mir::Mir;

/// The facts of one program.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UntypedReads {
    /// A `Set` or a `Map` holds functions.
    pub(crate) callback_containers: bool,
}

impl UntypedReads {
    /// The facts of `mir`.
    pub(in crate::emitter) fn of(mir: &Mir) -> Self {
        Self {
            callback_containers: mir.types.all().iter().any(|ty| holds_callbacks(mir, ty)),
        }
    }
}

/// Whether `ty` is a `Set` or a `Map` of functions, or of values that hold one
/// outside a type with impls of its own.
pub(in crate::emitter) fn holds_callbacks(mir: &Mir, ty: &Type) -> bool {
    matches!(ty, Type::Set(item) | Type::JsMap(_, item)
        if crate::generic_lifting::holds_bare_function(mir, *item))
}
