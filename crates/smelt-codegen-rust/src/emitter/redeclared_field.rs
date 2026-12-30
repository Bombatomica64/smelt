//! A field a subclass redeclares at a narrower type, in a nested class layout.
//!
//! A polymorphic hierarchy (`crate::class_polymorphism`) stores every field
//! once, in the inner record of the level that first declares it, so the one
//! JavaScript property is one place in memory whichever static type reads
//! it. A subclass may redeclare that property at a narrower type
//! (`class Dog extends Animal { declare food: string }` over
//! `food: string | number`, or `value: number` over `value: unknown`). The
//! storage keeps the declaring level's type; the subclass reads it through a
//! checked downcast to its own type and writes its own type back through an
//! upcast, the conversions every other seam between the two types already
//! renders (`rendered_at_type`).

use super::FunctionEmitter;
use crate::EmitError;
use crate::rust::RustExpr;
use smelt_hir::{Symbol, TypeId};
use smelt_mir::{LocalId, MirField};

impl FunctionEmitter<'_> {
    /// The type the nested layout stores `field` of the record `record_ty`
    /// at, when a nested ancestor level stores it at another type than the
    /// record's own (redeclared) one; `None` when the record stores it at its
    /// own type.
    ///
    /// The stored type is the storing level's declaration read at the
    /// record's base arguments, so a slot that only differs by its
    /// parameters' ABI (`Fn(&T)` against `Fn(f64)`, `record_slot_abi`) is not
    /// a redeclaration.
    pub(super) fn redeclared_field_storage(
        &self,
        record_ty: TypeId,
        field: Symbol,
    ) -> Option<TypeId> {
        let smelt_hir::Type::Class { name, args } = self.mir.types.get(record_ty)? else {
            return None;
        };
        crate::class_polymorphism::redeclared_field_storage(self.mir, self.context, *name, field)
            .or_else(|| {
                crate::class_polymorphism::erased_dictionary_storage(
                    self.mir,
                    self.context,
                    *name,
                    args,
                    field,
                )
            })
    }

    /// The value of `field`, which the record or class `owner` keeps at the place
    /// `place`: a copy, or the place itself for a number or a boolean, which Rust
    /// copies on its own.
    pub(super) fn stored_field_value(
        &self,
        place: RustExpr,
        owner: TypeId,
        field: Symbol,
    ) -> RustExpr {
        let stored = self.redeclared_field_storage(owner, field).or_else(|| {
            self.structural_record_fields(owner)?
                .iter()
                .find(|candidate| candidate.name == field)
                .map(|candidate| candidate.ty)
        });
        if stored.is_some_and(|ty| self.passes_by_copy(ty)) {
            place.owned()
        } else {
            place.cloned_value()
        }
    }

    /// [`Self::stored_field_value`] of the local `base`, read at `place`. An
    /// accessor of a view answers a guard, and the value is copied out of it.
    pub(super) fn local_field_value(
        &self,
        place: RustExpr,
        base: LocalId,
        owner: TypeId,
        field: Symbol,
    ) -> RustExpr {
        let is_guard = !self.local_reads_through_place(base, owner, field)
            && self.field_goes_through_accessors(base, owner);
        if is_guard {
            place.cloned_value()
        } else {
            self.stored_field_value(place, owner, field)
        }
    }

    /// `read`, a field at the type `stored` it is stored at
    /// ([`Self::redeclared_field_storage`]), at the type `own` the record has it
    /// at. A dictionary is the one object at both types.
    pub(super) fn stored_field_at_own_type(
        &self,
        read: &RustExpr,
        stored: TypeId,
        own: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let scope = self.render_scope();
        if self.is_erased_dictionary_of(stored, own) {
            return self.erased_dict_view(read, own, &scope);
        }
        if self.are_one_erased_dictionary(stored, own) {
            return Ok(read.clone());
        }
        self.rendered_at_type(read, stored, own, &scope)
    }

    /// The record type of the class the function being emitted belongs to,
    /// at its own type parameters (`Parser<V>` inside `impl<V> Parser<V>`).
    pub(super) fn own_class_record_ty(&self) -> Option<TypeId> {
        let declaring = match self.function.origin {
            smelt_mir::HirOrigin::ClassMethod { class, .. }
            | smelt_mir::HirOrigin::ClassConstructor { class, .. }
            | smelt_mir::HirOrigin::ClassStaticMethod { class, .. } => class,
            smelt_mir::HirOrigin::Body(_) => return None,
        };
        let owner = self.role.inherited_impl_owner().unwrap_or(declaring);
        crate::classes::class_self_type(self.mir, owner)
    }

    /// `value`, rendered at `field`'s own type on `record_ty`, converted to
    /// the type the nested layout stores it at (an upcast; unchanged when the
    /// field is not redeclared).
    pub(super) fn field_value_at_storage(
        &self,
        value: RustExpr,
        record_ty: TypeId,
        field: &MirField,
    ) -> Result<RustExpr, EmitError> {
        match self.redeclared_field_storage(record_ty, field.name) {
            Some(stored) => self.own_value_at_stored_type(&value, field.ty, stored),
            None => Ok(value),
        }
    }

    /// Whether both types are dictionaries of erased values over the same keys: one
    /// Rust type, whatever union the values are declared with.
    fn are_one_erased_dictionary(&self, stored: TypeId, own: TypeId) -> bool {
        let held = |ty| match self.mir.types.get(ty) {
            Some(smelt_hir::Type::Dict(key, value))
                if self.mir.types.get(*value) == Some(&smelt_hir::Type::Unknown)
                    || self.is_erased_union(*value) =>
            {
                Some(*key)
            }
            _ => None,
        };
        held(stored).is_some_and(|key| held(own) == Some(key))
    }

    /// `value`, of the type `own` a record has a field at, at the type `stored` it
    /// is stored at: the inverse of [`Self::stored_field_at_own_type`].
    pub(super) fn own_value_at_stored_type(
        &self,
        value: &RustExpr,
        own: TypeId,
        stored: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let scope = self.render_scope();
        if self.is_erased_dictionary_of(stored, own) {
            return self.erased_dict_storage(value, own, &scope);
        }
        if self.are_one_erased_dictionary(stored, own) {
            return Ok(value.clone());
        }
        self.rendered_at_type(value, own, stored, &scope)
    }

    /// The type a new `record_ty` holds the absent `field` at: that of its storage
    /// for a dictionary, which is then built there and not converted.
    pub(super) fn default_field_type(&self, record_ty: TypeId, field: &MirField) -> TypeId {
        self.redeclared_field_storage(record_ty, field.name)
            .filter(|stored| {
                matches!(
                    self.mir.types.get(*stored),
                    Some(smelt_hir::Type::Dict(_, held))
                        if self.mir.types.get(*held) == Some(&smelt_hir::Type::Unknown)
                )
            })
            .unwrap_or(field.ty)
    }
}
