//! Lists of records stored as one array per field, and the elements of them.
//!
//! `SmeltColumns<Reading>` stands wherever a `SmeltList<Reading>` would
//! ([`crate::columns`] decides for the type). An element is never a `Reading` there: a
//! loop, a variable or a parameter of a callback that is one holds a *row*, a value of
//! one reference to each field, and the only thing the program does with it is to read
//! a field ([`RustExpr::row`]):
//!
//! ```text
//! for (_, one) in all.borrow().iter().enumerate() { sum = sum + (*one.rain); }
//! ```
//!
//! Where a row cannot be held, because the list is appended to meanwhile, the element is
//! a copy of the record. Nothing writes a record of such a type or asks which object it
//! is, so a copy answers every read as the element does.

use super::*;
use crate::runtime_demand::Need;
use crate::rust::{RustExpr, RustType};
use smelt_mir::IndexBounds;
use smelt_mir::list_borrow::ElementBorrow;

impl FunctionEmitter<'_> {
    /// Whether lists of `item` are stored as columns.
    pub(super) fn has_columns(&self, item: TypeId) -> bool {
        self.context.columns.stored_record(self.mir, item).is_some()
    }

    /// The Rust type of a list of `item`, without its argument.
    pub(super) fn list_container(&self, item: TypeId) -> &'static str {
        if self.has_columns(item) {
            self.context.note_emitted_need(Need::Columns);
            "SmeltColumns"
        } else {
            "SmeltList"
        }
    }

    /// The type of a row whose record is written `record`: `soa-rs` declares it.
    pub(super) fn row_type(record: &RustType) -> RustType {
        RustType::raw(format!("{record}Ref<'_>"))
    }

    /// `local` as a row: the item of a loop, the parameter of a callback, or what the
    /// guard of an element gives. `None` where it is a record of its own.
    pub(super) fn row_value(&self, local: LocalId) -> Result<Option<RustExpr>, EmitError> {
        if !self.has_columns(self.local_decl(local)?.ty) {
            return Ok(None);
        }
        let is_item = self.enumeration().is_some_and(|plan| plan.item == local);
        let is_param = self.function.params.contains(&local) && !self.is_method_receiver(local);
        if is_item || is_param {
            return Ok(Some(RustExpr::row(self.local_name(local)?)));
        }
        if self.is_element_view(local) {
            let name = self.local_name(local)?;
            return Ok(Some(RustExpr::row(if self.is_walked_view(local) {
                // The item is a record of its own: no list was made.
                format!("::soa_rs::AsSoaRef::as_soa_ref({name})")
            } else {
                format!("{name}.get()")
            })));
        }
        Ok(None)
    }

    /// `value`, a list stored as columns, as the list of records that a value without a
    /// type can show.
    pub(super) fn columns_as_rows(&self, value: &RenderedValue) -> Option<RenderedValue> {
        let Some(Type::List(item)) = self.mir.types.get(value.ty()) else {
            return None;
        };
        self.has_columns(*item).then(|| {
            let rows = value.expr().postfix(".rows()").owned();
            RenderedValue::new(rows, value.ty())
        })
    }

    /// `list`, a list of `item`s that was read from a value without a type, as such lists
    /// are stored.
    pub(super) fn rows_as_columns(&self, list: RustExpr, item: TypeId) -> RustExpr {
        if self.has_columns(item) {
            RustExpr::chain(format!("SmeltColumns::new({}.into_vec())", list.tight())).owned()
        } else {
            list
        }
    }

    /// Whether `place` is a row or a field of one: the list keeps the value.
    pub(super) fn place_reads_row(&self, place: &Place) -> Result<bool, EmitError> {
        Ok(match place {
            Place::Local(base) | Place::Field { base, .. } => self.row_value(*base)?.is_some(),
            Place::Index { .. } | Place::Global { .. } => false,
        })
    }

    /// The guard of the element `at` of `list`, whose elements are `item`.
    pub(super) fn row_view(
        &self,
        (list, at): (&RustExpr, &RustExpr),
        bounds: &IndexBounds,
        item: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // Only a loop reads an element that nothing asks for, and it stays in its list.
        let IndexBounds::Required(_) = bounds else {
            return Ok(list.postfix(format!(".row_at({})", at.delimited())));
        };
        let missing = self.missing_element(bounds, item)?;
        Ok(list.postfix(format!(
            ".row({}).unwrap_or_else(|| {})",
            at.delimited(),
            missing.delimited()
        )))
    }

    /// A copy of the `record` that `row` shows.
    pub(super) fn row_record(&self, row: &RustExpr, record: TypeId) -> Result<RustExpr, EmitError> {
        let name = self.rendered_type(record)?;
        Ok(RustExpr::chain(format!(
            "<{name} as ::soa_rs::SoaClone>::soa_clone({})",
            row.delimited()
        ))
        .owned())
    }

    /// A copy of the element `at` of `list`, whose elements are `item`.
    pub(super) fn row_copy(
        &self,
        (list, at): (&RustExpr, &RustExpr),
        bounds: &IndexBounds,
        item: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let missing = self.missing_element(bounds, item)?;
        Ok(list
            .postfix(format!(
                ".copy_at({}).unwrap_or_else(|| {})",
                at.delimited(),
                missing.delimited()
            ))
            .owned())
    }

    /// The element `smelt_item` of a walk over a list as its callback takes it: the row
    /// itself while the list is borrowed, a row of the copy, or of a reference to it,
    /// where it is not.
    pub(super) const fn walked_row(borrow: ElementBorrow) -> &'static str {
        match borrow {
            ElementBorrow::Hold => "smelt_item",
            ElementBorrow::Release => "{ use ::soa_rs::AsSoaRef as _; smelt_item.as_soa_ref() }",
        }
    }
}
