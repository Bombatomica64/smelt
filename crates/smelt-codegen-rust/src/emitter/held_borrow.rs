//! A field of a shared object used where it is, not through a second handle.
//!
//! An object with a cell of its own reads a field by copying it out:
//! `self.0.borrow().items.clone()`. For a list, a map or another object that is
//! a new handle on the same value, made to be dropped at the end of the
//! statement. A hand port writes the field:
//!
//! ```text
//! let mut _smelt_tmp_2 = self.0.borrow().items.clone();     // before
//! _smelt_tmp_2.borrow_mut().push(x);
//! self.0.borrow().items.borrow_mut().push(x);               // after
//! ```
//!
//! Two reads are written so:
//!
//! - One whose value is only looked at in its own statement
//!   ([`FunctionEmitter::operand_borrow_expr`]). The guard of the copying read
//!   lived to the end of that statement already, so leaving out the copy holds
//!   nothing longer.
//! - One into a temporary that only names the field for the operation after it.
//!   [`smelt_mir::borrow_region`] decides which those are; the temporary then
//!   has no statement and no declaration, and reads as the field.
//!
//! Requirements, checked by the `field_used_in_place` node-parity fixture and
//! the analysis tests:
//!
//! - behaviour: the operation finds the value the temporary would have held,
//!   and nothing it does borrows the object's cell to write it.
//! - types: the field has the temporary's own type.

use super::*;
use crate::rust::RustExpr;
pub(super) use smelt_mir::borrow_region::NamedField;

impl FunctionEmitter<'_> {
    /// Whether `local` is written as the field it was read from.
    pub(super) fn is_named_field(&self, local: LocalId) -> bool {
        self.named_fields().contains_key(&local)
    }

    /// The field `local` is written as, or `None` for any other local.
    pub(super) fn named_field_expr(&self, local: LocalId) -> Result<Option<RustExpr>, EmitError> {
        match self.named_fields().get(&local) {
            Some((base, field)) => self.field_in_place_expr(*base, *field).map(Some),
            None => Ok(None),
        }
    }

    /// Whether `place` is a local written as a field, or reads through one: a
    /// place behind the object's guard, which a move has to copy out of.
    pub(super) fn place_reads_named_field(&self, place: &Place) -> bool {
        match place {
            Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. } => self.is_named_field(*local),
            Place::Global { .. } => false,
        }
    }

    /// The elements of `list`, for a binding that later statements use, after
    /// the statement that makes what they are borrowed from last as long (empty
    /// where it does already).
    ///
    /// A field of a shared object, read by a copy or named where it is, and a
    /// binding held in shared closure storage are only there until the end of
    /// their statement, so those need a handle on the list.
    pub(super) fn list_read_past_statement(
        &self,
        list: &Operand,
    ) -> Result<(String, RustExpr), EmitError> {
        let text = self.operand_borrow_expr(list)?;
        let behind_guard = match list.place() {
            Some(place) => {
                self.place_reads_named_field(place) || self.borrowed_field_expr(place)?.is_some()
            }
            None => false,
        };
        let ends_with_statement = behind_guard
            || text.has_clone_tail()
            || list
                .local()
                .is_some_and(|local| self.local_uses_shared_capture_storage(local));
        Ok(if ends_with_statement {
            (
                format!("let smelt_list = {}; ", text.cloned_value().delimited()),
                list_read_expr(&RustExpr::path("smelt_list")),
            )
        } else {
            (String::new(), list_read_expr(&text))
        })
    }

    /// `place`, a field of a shared object, where it is; `None` for a place
    /// that is no such field, or whose read does more than copy it out.
    pub(super) fn borrowed_field_expr(&self, place: &Place) -> Result<Option<RustExpr>, EmitError> {
        let Place::Field { base, field } = place else {
            return Ok(None);
        };
        if self.read_is_released(place) || !self.field_is_read_in_place(*base, *field)? {
            return Ok(None);
        }
        self.field_in_place_expr(*base, *field).map(Some)
    }

    /// `base.0.borrow().field`, or `(*base.smelt_read_field())` where the
    /// object may be a view: the accessor answers a guard, and an operator does
    /// not look through one.
    fn field_in_place_expr(&self, base: LocalId, field: Symbol) -> Result<RustExpr, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let read =
            self.reference_field_read_expr_at(&self.local_value(base)?, base, base_ty, field)?;
        let is_guard = self.field_goes_through_accessors(base, base_ty)
            && !self.local_reads_through_place(base, base_ty, field);
        Ok(if is_guard {
            RustExpr::atom(format!("(*{})", read.tight()))
        } else {
            read
        })
    }

    /// Whether reading `field` of `base` is a copy out of the object's cell and
    /// nothing else: no getter, no view, no conversion. The check of a value kept
    /// beside the field (`crate::stray_storage`) comes before the borrow.
    fn field_is_read_in_place(&self, base: LocalId, field: Symbol) -> Result<bool, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        Ok(
            self.place_is_reference_class_field(&Place::Field { base, field })
                && self.union_projection(base).is_none()
                && !self.reads_through_view(base_ty, field)?
                && !self.storage_field_is_function(base_ty, field)
                && !crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field)
                && !crate::accessor_prelude::is_accessor_field_of_type(self.mir, base_ty, field)
                && self.descriptor_for_field(base_ty, field).is_none()
                && self.redeclared_field_storage(base_ty, field).is_none()
                && self
                    .settled_absences(self.field_place_ty(base, field)?)
                    .is_none(),
        )
    }

    /// The temporaries of this body written as the field they are read from.
    ///
    /// [`smelt_mir::borrow_region`] answers for the program. The Rust text adds
    /// its own conditions: the read is a plain one, of an object that is no view
    /// (a view may convert what it reads, each time), the temporary has the
    /// field's type and an ordinary binding, and no local keeps a view of an
    /// element of it, which would outlive the guard.
    fn named_fields(&self) -> &HashMap<LocalId, NamedField> {
        self.named_fields.get_or_init(|| {
            let owner = self.list_body.map(BodyOwner::from);
            let Some(names) = owner.and_then(|it| self.context.field_names(self.mir).of(it)) else {
                return HashMap::new();
            };
            names
                .iter()
                .filter(|(local, name)| self.writes_as_field(**local, **name).unwrap_or(false))
                .map(|(local, name)| (*local, *name))
                .collect()
        })
    }

    /// The Rust-side conditions of [`Self::named_fields`].
    fn writes_as_field(
        &self,
        local: LocalId,
        (base, field): NamedField,
    ) -> Result<bool, EmitError> {
        Ok(self.field_is_read_in_place(base, field)?
            // The check of a kept value may throw, so it stays where the program reads.
            && !self.reads_through_place(self.local_decl(base)?.ty, field)
            && !self.field_goes_through_accessors(base, self.local_decl(base)?.ty)
            && self.field_place_ty(base, field)? == self.local_decl(local)?.ty
            && self.union_projection(local).is_none()
            && !self.local_is_vec_list(local)
            && !self.local_uses_shared_capture_storage(local)
            && !self.local_is_maybe_unbound(local)?
            && !self.views_an_element_of(local))
    }
}
