//! What reading a value back from its untyped form has to know of the program.
//!
//! An instance held as `any` answers `[Symbol.iterator]` as a method of its class,
//! not as its own property. A `Set<(state: S) => void>` of a `Store<S>` holds a
//! function type no `SmeltFromUnknown` is written for, so its elements are
//! converted where the container is, by closures that can name `S`. Both cost
//! text only in a program that has them.

use smelt_hir::{Type, TypeId};
use smelt_mir::Mir;
use smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_ITERATOR;

/// The facts of one program.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UntypedReads {
    /// A class declares a `[Symbol.iterator]()` method.
    pub(crate) iterator_methods: bool,
    /// A `Set` or a `Map` holds functions over a type parameter.
    pub(crate) generic_callback_containers: bool,
}

impl UntypedReads {
    /// The facts of `mir`.
    pub(in crate::emitter) fn of(mir: &Mir) -> Self {
        Self {
            iterator_methods: mir.functions.iter().any(|function| {
                matches!(function.origin, smelt_mir::HirOrigin::ClassMethod { method, .. }
                    if mir.symbols.get(method) == Some(SMELT_SYMBOL_ITERATOR))
            }),
            generic_callback_containers: mir
                .types
                .all()
                .iter()
                .any(|ty| holds_generic_callbacks(mir, ty)),
        }
    }
}

/// Whether `ty` is a `Set` or a `Map` of functions over a type parameter.
pub(in crate::emitter) fn holds_generic_callbacks(mir: &Mir, ty: &Type) -> bool {
    matches!(ty, Type::Set(item) | Type::JsMap(_, item) if is_generic_callback(mir, *item))
}

/// Whether `item` is a function type over a type parameter.
pub(in crate::emitter) fn is_generic_callback(mir: &Mir, item: TypeId) -> bool {
    matches!(mir.types.get(item), Some(Type::Function(_)))
        && crate::deep_equality::mentions_type_param(mir, item, 0)
}
