//! The fields that a class or an interface of the program stores.
//!
//! A read of one only loads a value. A name that a getter answers anywhere in the
//! program is not among them.

#![expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId, TypeInterner};

use crate::{MirClass, MirField, MirInterface};

/// The fields a read of which only loads a value.
pub(crate) struct StoredFields {
    /// By class and field.
    pub(crate) classes: HashSet<(Symbol, Symbol)>,
    /// By interface and field.
    pub(crate) interfaces: HashSet<(Symbol, Symbol)>,
}

impl StoredFields {
    /// Every field the program's classes and interfaces store, less the names a
    /// getter answers anywhere.
    pub(crate) fn of(
        classes: &[MirClass],
        interfaces: &[MirInterface],
        accessor_fields: &[(Symbol, Symbol)],
    ) -> Self {
        let computed: HashSet<Symbol> = classes
            .iter()
            .flat_map(|class| class.descriptors.iter().map(|descriptor| descriptor.name))
            .chain(accessor_fields.iter().map(|(_, field)| *field))
            .collect();
        let stored = |owner: Symbol, fields: &[MirField]| {
            let names = fields.iter().map(|field| field.name);
            let plain = names.filter(|name| !computed.contains(name));
            plain.map(|name| (owner, name)).collect::<Vec<_>>()
        };
        Self {
            classes: classes
                .iter()
                .flat_map(|class| stored(class.name, &class.fields))
                .collect(),
            interfaces: interfaces
                .iter()
                .flat_map(|interface| stored(interface.name, &interface.fields))
                .collect(),
        }
    }

    /// Whether `field` of a value of type `ty`, a class or an interface, is only a
    /// place in it: a read or a write of it runs no code and touches nothing else.
    pub(crate) fn are_places(&self, types: &TypeInterner, ty: TypeId, field: Symbol) -> bool {
        let Some(Type::Class { name, .. }) = types.get(ty) else {
            return false;
        };
        let key = (*name, field);
        self.classes.contains(&key) || self.interfaces.contains(&key)
    }
}
