//! Which types hold a value that is only known at run time, so that reading a
//! member of it can find the value absent and throw.
//!
//! `unknown`, `any` and a type parameter do, and so does an object type the
//! program does not declare: an intersection or a type literal that names no
//! class and no interface has no Rust type of its own, and is held erased. The
//! rule is the one the backend renders by (`class_name_renders_erased`).
//!
//! A value of the type `Error` is what the program says is one (`(thrown as
//! Error).message`), so it may be absent too, or have a `message` that is no text.

use std::collections::HashSet;

use smelt_hir::{Symbol, SymbolInterner, Type, TypeId, TypeInterner};

use crate::Mir;

/// The types of one program whose values are held erased.
#[derive(Debug, Default)]
pub(super) struct ErasedReceivers {
    /// The names of the object types without a declaration, and of the error classes.
    undeclared: HashSet<Symbol>,
}

impl ErasedReceivers {
    /// Those of `krate`.
    pub(super) fn of_hir(krate: &smelt_hir::Crate) -> Self {
        let declared = krate
            .items
            .iter()
            .filter_map(|item| match item {
                smelt_hir::Item::Class(class) => Some(class.name),
                smelt_hir::Item::Interface(interface) => Some(interface.name),
                smelt_hir::Item::Function(_)
                | smelt_hir::Item::TypeAlias(_)
                | smelt_hir::Item::Const(_)
                | smelt_hir::Item::MutableGlobal(_) => None,
            })
            .chain(krate.mentioned_shapes.iter().map(|shape| shape.name))
            .collect();
        Self::without(&declared, &krate.types, &krate.symbols)
    }

    /// Those of `mir`.
    pub(super) fn of_mir(mir: &Mir) -> Self {
        let declared = mir
            .classes
            .iter()
            .map(|class| class.name)
            .chain(mir.interfaces.iter().map(|interface| interface.name))
            .collect();
        Self::without(&declared, &mir.types, &mir.symbols)
    }

    /// The object types of `types` that are neither in `declared` nor a host
    /// class with a Rust type of its own.
    fn without(declared: &HashSet<Symbol>, types: &TypeInterner, symbols: &SymbolInterner) -> Self {
        let undeclared = types
            .all()
            .iter()
            .filter_map(|ty| {
                let Type::Class { name, .. } = ty else {
                    return None;
                };
                Some(*name)
            })
            .filter(|name| !declared.contains(name))
            .filter(|name| {
                !symbols
                    .get(*name)
                    .and_then(smelt_stdlib::typescript_stdlib_class)
                    .is_some_and(|class| {
                        class.has_concrete_runtime_type()
                            && class != smelt_stdlib::StdlibClass::Error
                    })
            })
            .collect();
        Self { undeclared }
    }

    /// Whether a member read of a value of type `receiver` throws when the
    /// value is absent. A typed receiver is proven present before the read.
    pub(super) fn member_read_can_throw(&self, types: &TypeInterner, receiver: TypeId) -> bool {
        match types.get(receiver) {
            Some(Type::Unknown | Type::TypeParam { .. }) => true,
            Some(Type::Class { name, .. }) => self.undeclared.contains(name),
            _ => false,
        }
    }
}
