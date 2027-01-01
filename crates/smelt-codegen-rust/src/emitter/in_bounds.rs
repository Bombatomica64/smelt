//! Emission of list reads and stores proven in bounds ([`IndexBounds::ProvenInBounds`]).
//!
//! `smelt_mir::opt::InBoundsReads` marks a read `xs[i]` when it proves
//! `0 <= i < xs.len()` on every run reaching it. A hand port writes `xs[i]`
//! there; this module emits exactly that, as `xs.borrow()[i]` for a number or a
//! `bool` and `xs.borrow()[i].clone()` for the rest, instead of the total read
//! `xs.borrow().get(i).cloned().unwrap_or_else(|| missing)`.
//!
//! A store `xs[i] = v` proven so changes no length: it is written as that,
//! without the branch that appends at the end or fills a gap.
//!
//! Both answer the same value whenever the fact holds (an in-range slot is
//! returned as it is, a hole included). Rust's own `Index` bounds check stays:
//! should a fact ever be wrong, the program panics; it never reads a wrong
//! element and never reaches undefined behavior (no `get_unchecked`).
//!
//! Only a plain `List` base with a `FixedInt` or constant index is rewritten;
//! every other shape (an optional list, a typed array, a union, a `match`
//! receiver) keeps its own total read, so the mark is ignored there.

use super::*;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use smelt_mir::IndexBounds;

impl FunctionEmitter<'_> {
    /// The direct read of a proven in-bounds list element, or `None` when the
    /// read is not proven or not a plain list read with an integer index.
    pub(super) fn proven_in_bounds_read_expr(
        &self,
        base: LocalId,
        index: &Operand,
        bounds: &IndexBounds,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(slot) = self.proven_slot_text(base, index, bounds)? else {
            return Ok(None);
        };
        let Some(Type::List(element)) = self.mir.types.get(self.local_decl(base)?.ty) else {
            return Ok(None);
        };
        if self.has_columns(*element) {
            return Ok(None);
        }
        // `f64`, `bool` and the integers are `Copy`: the read is already a value.
        let copied = matches!(
            self.mir.types.get(*element),
            Some(Type::Bool | Type::Int | Type::Float | Type::FixedInt(_))
        );
        let base_text = self.local_value(base)?;
        // One element of a list that holds a value of another type is read alone.
        if self.context.demand().has(Need::PyWide) && !base_text.is_plain_vec() {
            return Ok(None);
        }
        let element_text = list_read_expr(&base_text).postfix(format!("[{slot}]"));
        Ok(Some(if copied {
            element_text
        } else {
            element_text.cloned_value()
        }))
    }

    /// The slot that `base[index]` reads or stores into, as a `usize`, where the
    /// element is proven to be there; `None` where it is not, or where `base` is
    /// no plain list or `index` no integer.
    pub(super) fn proven_slot_text(
        &self,
        base: LocalId,
        index: &Operand,
        bounds: &IndexBounds,
    ) -> Result<Option<String>, EmitError> {
        let is_list = matches!(
            self.mir.types.get(self.local_decl(base)?.ty),
            Some(Type::List(_))
        );
        if !bounds.is_proven() || !is_list {
            return Ok(None);
        }
        // The fact says that a signed index is not negative, so the cast keeps its
        // value. If the fact were wrong, a negative one would wrap past any
        // length, which `[]` refuses with a panic.
        let index_ty = self.mir.types.get(self.operand_ty(index)?);
        let index_text = match (constant_index_text(index), index_ty) {
            (Some(text), _) => text,
            (None, Some(Type::FixedInt(smelt_hir::IntWidth::Usize))) => {
                self.operand_expr(index)?.delimited().to_owned()
            }
            (None, Some(Type::FixedInt(_))) => {
                format!("{} as usize", self.operand_expr(index)?.as_cast_operand())
            }
            _ => return Ok(None),
        };
        Ok(Some(index_text))
    }
}

/// The slot a constant index names, as a Rust integer literal. `None` for a
/// constant that names no slot, and for an index that is no constant.
pub(super) fn constant_index_text(index: &Operand) -> Option<String> {
    let Operand::Const(constant) = index else {
        return None;
    };
    constant.list_slot().map(|slot| slot.to_string())
}
