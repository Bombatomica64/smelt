//! What `T[K]` is in the body that a generic function has for one type.
//!
//! ```ts
//! function column<T, K extends keyof T>(rows: T[], key: K): T[K][] {
//!     return rows.map((row) => row[key]);
//! }
//! column(sales, "qty");  // number[]
//! ```
//!
//! The body for `Sale` reads a property of a `Sale`, and its key alone does not say which:
//! `K` is a string there. The signature of the call does: its result is a `number[]`, so
//! `T[K]` is a `number`. The read has that type, and the key is one of the properties of
//! that type (`lowering/literal_texts.rs`), so nothing else is read.
//!
//! The type is in what asks for the body (`smelt_hir::instances`), which has the types of
//! the parameters and the result. Calls with other keys of the same type share the body.
//! Where a signature names `T[K]` nowhere, as `total<T, K extends keyof T>(rows: T[], key:
//! K): number` does, the read is of any property.

use oxc::ast::ast::{TSIndexedAccessType, TSType, TSTypeName};
use oxc::span::Span;
use smelt_hir::{Type, TypeId};
use smelt_ts_model::TsTypeKind;

use crate::lowering::ModuleBuilder;
use crate::lowering::support::source_spelling;
use crate::{BoundAccess, OverloadSignature};

/// A [`BoundAccess`] by the names its type parameters have in the source.
pub(in crate::lowering) struct NamedAccess {
    /// The name of what is read.
    pub(in crate::lowering) object: String,
    /// The name of the key.
    pub(in crate::lowering) key: String,
    /// The type of the property.
    pub(in crate::lowering) ty: TypeId,
}

impl ModuleBuilder<'_> {
    /// What each `T[K]` of `declared` is where the arguments have the types `params`, and
    /// the result `return_ty`.
    pub(in crate::lowering) fn bound_accesses(
        &mut self,
        declared: &OverloadSignature,
        params: &[TypeId],
        return_ty: TypeId,
    ) -> Vec<BoundAccess> {
        let slots = declared.deferred_params.iter().zip(params);
        let slots = slots.filter_map(|(deferred, ty)| Some(((*deferred)?, *ty)));
        let mut found = Vec::new();
        for (deferred, ty) in slots.chain(declared.deferred_return.map(|own| (own, return_ty))) {
            self.collect_accesses(deferred, ty, &mut found);
        }
        found
    }

    /// Adds what the accesses of `deferred` are where it is `actual`.
    fn collect_accesses(&mut self, deferred: TypeId, actual: TypeId, found: &mut Vec<BoundAccess>) {
        if !self.mentions_indexed_access(deferred) || self.type_holds_erased_part(actual) {
            return;
        }
        let types = &self.ctx.krate.types;
        let (Some(declared), Some(given)) =
            (types.get(deferred).cloned(), types.get(actual).cloned())
        else {
            return;
        };
        match declared {
            Type::IndexedAccess { object, index } => {
                let (Some(Type::TypeParam { name: object }), Some(Type::TypeParam { name: key })) =
                    (types.get(object), types.get(index))
                else {
                    return;
                };
                let access = BoundAccess {
                    object: *object,
                    key: *key,
                    ty: actual,
                };
                let same =
                    |own: &&mut BoundAccess| own.object == access.object && own.key == access.key;
                match found.iter_mut().find(same) {
                    Some(known) if self.type_accepts_all_of(known.ty, actual) => {}
                    Some(known) => known.ty = self.union_of_member_types(&[known.ty, actual]),
                    None => found.push(access),
                }
            }
            Type::Optional(inner, _) => {
                let present = match given {
                    Type::Optional(present, _) => present,
                    _ => actual,
                };
                self.collect_accesses(inner, present, found);
            }
            _ if self.same_shape(deferred, actual) => {
                for (part, own) in declared.children().zip(given.children()) {
                    self.collect_accesses(part, own, found);
                }
            }
            _ => {}
        }
    }

    /// What `object[key]` is in the body being lowered, for two type parameters that have
    /// types there.
    fn bound_access(&self, object: &str, key: &str) -> Option<TypeId> {
        let mut known = self.named_accesses.iter();
        known
            .find(|own| own.object == object && own.key == key)
            .map(|own| own.ty)
    }

    /// What the annotation `indexed` is in the body being lowered, if it is a [`BoundAccess`].
    pub(in crate::lowering) fn bound_access_type(
        &self,
        indexed: &TSIndexedAccessType<'_>,
    ) -> Option<TypeId> {
        let name = |ty: &TSType<'_>| match ty {
            TSType::TSTypeReference(named) if named.type_arguments.is_none() => {
                match &named.type_name {
                    TSTypeName::IdentifierReference(own) => Some(own.name.to_string()),
                    _ => None,
                }
            }
            _ => None,
        };
        self.bound_access(&name(&indexed.object_type)?, &name(&indexed.index_type)?)
    }

    /// What the read at `key` of the value at `object` is in the body being lowered, if the
    /// types of the two are type parameters that have types there.
    pub(in crate::lowering) fn bound_access_read(&self, object: Span, key: Span) -> Option<TypeId> {
        if self.named_accesses.is_empty() {
            return None;
        }
        let facts = self.ts_facts?;
        let name = |at: Span| {
            let id = facts.type_id_at(&self.path, at.start, at.end)?;
            match &facts.types.get(id)?.kind {
                TsTypeKind::TypeParameter { name, .. } => Some(name.as_str()),
                _ => None,
            }
        };
        self.bound_access(name(object)?, name(key)?)
    }

    /// The names of the properties of a record of type `record` that a key of the type
    /// parameter `key`, one of the names of `object`, can be: those of the type that
    /// `object[key]` is. `None` where that is not known.
    pub(in crate::lowering) fn names_read_as(
        &self,
        record: TypeId,
        (object, key): (&str, &str),
    ) -> Option<Vec<String>> {
        let read = self.bound_access(object, key)?;
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(record) else {
            return None;
        };
        let fields = match self.class_by_symbol(name) {
            Some(class) => &class.fields,
            None => &self.find_interface(name)?.fields,
        };
        let of_type = fields
            .iter()
            .filter(|field| self.type_accepts_all_of(read, field.ty));
        of_type
            .map(|field| source_spelling(&self.ctx.krate, field.name).map(str::to_owned))
            .collect()
    }
}
