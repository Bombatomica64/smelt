//! Emission of list reads proven in bounds ([`IndexBounds::ProvenInBounds`]).
//!
//! `smelt_mir::opt::CertifiedBounds` marks a read `xs[i]` when a certified
//! linear fact proves `0 <= i < xs.len()` on every run reaching it. A hand port
//! writes `xs[i]` there; this module emits exactly that, as
//! `xs.borrow()[i].clone()` instead of the total read
//! `xs.borrow().get(i).cloned().unwrap_or_else(|| missing)`.
//!
//! Both answer the same value whenever the fact holds (an in-range slot is
//! returned as it is, a hole included). Rust's own `Index` bounds check stays:
//! should a fact ever be wrong, the program panics; it never reads a wrong
//! element and never reaches undefined behavior (no `get_unchecked`).
//!
//! Only a plain `List` base with a `FixedInt` index is rewritten; every other
//! shape (an optional list, a typed array, a union, a `match` receiver) keeps
//! its own total read, so the mark is ignored there.

use super::*;
use crate::rust::RustExpr;
use smelt_mir::IndexBounds;

impl FunctionEmitter<'_> {
    /// The direct read of a proven in-bounds list element, or `None` when the
    /// read is not proven or not a plain list read with an integer index.
    pub(super) fn proven_in_bounds_read_expr(
        &self,
        base: LocalId,
        index: &Operand,
        bounds: IndexBounds,
    ) -> Result<Option<RustExpr>, EmitError> {
        if bounds != IndexBounds::ProvenInBounds {
            return Ok(None);
        }
        let Some(&Type::List(item)) = self.mir.types.get(self.local_decl(base)?.ty) else {
            return Ok(None);
        };
        // The group finds the element (`list_item_read`).
        if self.uses_list_group(item)? && !self.local_is_vec_list(base) {
            return Ok(None);
        }
        // A signed index goes through the read conversion: a negative value
        // (only possible if the fact were wrong) becomes `usize::MAX`, which
        // `[]` refuses with a panic.
        let Some(index_text) = self.fixed_int_index_expr(
            index,
            "usize::try_from(smelt_normalized).unwrap_or(usize::MAX)",
        )?
        else {
            return Ok(None);
        };
        let base_text = self.local_value(base)?;
        Ok(Some(
            list_read_expr(&base_text).postfix(format!("[{}].clone()", index_text.delimited())),
        ))
    }
}
