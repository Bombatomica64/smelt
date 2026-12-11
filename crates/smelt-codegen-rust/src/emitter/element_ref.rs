//! List element reads rendered the way a hand port reads them: in place where
//! nothing can write the list meanwhile, as a copy whose borrow ends early
//! where something can.
//!
//! The total read `xs.borrow().get(i).cloned().unwrap_or_else(|| missing)`
//! copies the element (for a record, an allocation per field per read) and its
//! `Ref` guard lives to the end of the Rust statement. A hand port of
//! `sumBy(items, getValue)` takes `items: &[T]` and calls `get_value(&items[i])`:
//! no copy. [`smelt_mir::list_borrow`] decides, per body and list, which of two
//! renderings every element read of the list gets:
//!
//! - [`ElementBorrow::Hold`]: no statement reading an element runs code that
//!   may write the list. A read whose every use borrows the value
//!   ([`FunctionEmitter::operand_borrow_expr`]'s contract: a `&T` argument, a
//!   comparison, a `&self` receiver) renders as `(*xs.element_ref(i, || missing))`,
//!   a `&T` view under the very borrow the copying read held for the same
//!   statement. Other reads keep the copying form.
//! - [`ElementBorrow::Release`]: some statement reads an element and runs code
//!   that may write the list (a callback pushing to the array it reads, through
//!   the argument it is handed or a captured alias). Every read of the list
//!   renders as `({ let smelt_element = <copying read>; smelt_element })`: the
//!   block's `let` drops the `Ref` before the statement goes on, so the code it
//!   runs may borrow the list mutably, as JavaScript lets it.
//!
//! Requirements, checked on valid source by the node-parity hazard fixture and
//! the borrow-form tests:
//!
//! - behaviour: both forms answer the value the copying read answers, the
//!   missing value past the end included; the release form additionally lets a
//!   write in the statement's own code land instead of panicking "already
//!   borrowed", and a later read observes it (the loop re-reads `length`).
//! - types: the view has the element's own type `T` and the block yields a `T`,
//!   so nothing is erased or converted and every consumer's type is unchanged.
//!
//! Only a plain `List` local is rewritten. A list read through shared closure
//! storage or a maybe-unbound binding keeps its own receiver path; synthetic
//! emitters with no MIR body key keep the copying form.

use super::*;
use crate::rust::RustExpr;
use smelt_mir::list_borrow::ElementBorrow;

impl FunctionEmitter<'_> {
    /// How element reads of the list local `base` borrow in this body, or
    /// `None` when the emitter renders no analysed body.
    fn element_borrow(&self, base: LocalId) -> Option<ElementBorrow> {
        let body = self.list_body?;
        Some(
            self.context
                .list_borrow_facts(self.mir)
                .element_borrow(body, base),
        )
    }

    /// Whether every element read of the list local `base` must end its
    /// borrow before its statement goes on ([`ElementBorrow::Release`]).
    /// A list local emitted as a plain `Vec<T>` (`vec_list_locals`) has no
    /// shared borrow to hold or release: only its frame names it, so its reads
    /// keep the `Vec` indexing.
    pub(super) fn element_read_releases(&self, base: LocalId) -> Result<bool, EmitError> {
        Ok(!self.local_is_vec_list(base)
            && matches!(
                self.mir.types.get(self.local_decl(base)?.ty),
                Some(Type::List(_))
            )
            && self.element_borrow(base) == Some(ElementBorrow::Release))
    }

    /// `read`, an element read of a list whose reads release their borrow,
    /// scoped so its `Ref` guard ends with the block. Parenthesized, so the
    /// block never opens a statement (`{ .. }.len()` would parse as a block
    /// statement followed by `.len()`).
    pub(super) fn released_element_read(read: &RustExpr) -> RustExpr {
        RustExpr::atom(format!(
            "({{ let smelt_element = {}; smelt_element }})",
            read.delimited()
        ))
    }

    /// `(*xs.element_ref(i, || missing))` for an element read of a plain list
    /// whose reads may hold the borrow and whose copy may allocate, or `None`.
    /// Only for a read whose every use borrows the value (see the module docs).
    pub(super) fn list_element_ref_expr(
        &self,
        place: &Place,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Place::Index {
            base,
            index,
            negative,
            ..
        } = place
        else {
            return Ok(None);
        };
        let Some(Type::List(item_ty)) = self.mir.types.get(self.local_decl(*base)?.ty) else {
            return Ok(None);
        };
        if self.local_is_vec_list(*base)
            || self.element_borrow(*base) != Some(ElementBorrow::Hold)
            || !self.copy_may_allocate(*item_ty)
            || self.place_reads_through_shared_capture(place)
            || self.local_is_maybe_unbound(*base)?
        {
            return Ok(None);
        }
        let base_text = self.local_value(*base)?;
        let index_text =
            self.normalized_read_index_expr(&base_text.postfix(".len()"), index, *negative)?;
        let missing = self.element_missing_value(*item_ty)?;
        Ok(Some(RustExpr::chain(format!(
            "(*{})",
            base_text
                .postfix(format!(
                    ".element_ref({index_text}, || {missing})",
                    index_text = index_text.delimited(),
                    missing = missing.delimited()
                ))
                .tight()
        ))))
    }

    /// Whether copying a value of type `ty` may allocate, so a view that
    /// replaces the copy saves work. A string, a collection, a function, an
    /// erased value, a host class and a reference-class instance are
    /// reference-counted handles whose copy is a count bump: a view saves
    /// nothing there and only reads less directly. A type parameter may be
    /// instantiated at a record, so it counts as allocating.
    fn copy_may_allocate(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { .. }) => true,
            // A declared record (class or interface) held by value; a host class
            // (`RegExp`, a match) is a runtime handle.
            Some(Type::Class { .. }) => {
                !self.is_reference_class_type(ty) && self.structural_record_fields(ty).is_some()
            }
            Some(Type::Tuple(items) | Type::Union(items)) => {
                items.iter().any(|item| self.copy_may_allocate(*item))
            }
            Some(Type::Optional(inner, _)) => self.copy_may_allocate(*inner),
            _ => false,
        }
    }
}
