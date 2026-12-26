//! `sorted`, `min` and `max` of values that answer `<` themselves.
//!
//! ```text
//! def first[T: Ordered](xs: list[T]) -> T:
//!     return sorted(xs)[0]
//! ```
//!
//! `first` stays generic: the sort is the one every Python list has
//! (`runtime/py_sort.rs`), and asks its `T` for each comparison
//! (`SmeltPyTyped::smelt_order`). An instance of a class with `__lt__` answers
//! the same way. A comparison that raises ends the sort, whose caller gets what
//! it raised.

use smelt_hir::{NumericExtremaOp, Type, TypeId};
use smelt_mir::Operand;

use super::call::RenderedCall;
use super::list_ordering::PySortTarget;
use super::{EmitError, FunctionEmitter, list_read_expr};
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// The item type of the list `list`.
    fn ordered_item(&self, list: &Operand) -> Result<TypeId, EmitError> {
        match self.mir.types.get(self.operand_ty(list)?) {
            Some(Type::List(item)) => Ok(*item),
            _ => Err(EmitError::new("a Python ordering needs a list")),
        }
    }

    /// Renders `sorted(xs, key=.., reverse=..)` (`Rvalue::PySorted`).
    pub(in crate::emitter) fn python_sorted_call(
        &self,
        list: &Operand,
        key: Option<&Operand>,
        reverse: bool,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let target = PySortTarget::Items("&mut smelt_sorted".to_owned());
        let (prefix, call) = self.py_sort_call(&target, key, reverse, self.ordered_item(list)?)?;
        let items = list_read_expr(&self.operand_borrow_expr(list)?).cloned_value();
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{{ let mut smelt_raised = None; {prefix}let mut smelt_sorted = {items}; {call}; smelt_raised.map_or_else(|| Ok(SmeltList::from(smelt_sorted)), Err) }}",
                items = items.tight()
            ))),
            self.operand_ty(list)?,
        ))
    }

    /// Renders `min(xs, key=..)` or `max(xs, key=..)` (`Rvalue::PyExtremum`).
    pub(in crate::emitter) fn python_extremum_call(
        &self,
        op: NumericExtremaOp,
        list: &Operand,
        key: Option<&Operand>,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let item_ty = self.ordered_item(list)?;
        let (order, name) = match op {
            NumericExtremaOp::Min => ("SmeltPyOrder::Lt", "min"),
            NumericExtremaOp::Max => ("SmeltPyOrder::Gt", "max"),
        };
        let (prefix, candidates) = if let Some(key_operand) = key {
            let extrema_key = self.python_extrema_key(list, key_operand, item_ty)?;
            (
                format!(
                    "let mut smelt_extrema_key = {}; let smelt_items = {}; ",
                    extrema_key.closure, extrema_key.items
                ),
                format!(
                    "{}.map(|{}| ({}, smelt_item))",
                    extrema_key.walk, extrema_key.entry, extrema_key.call
                ),
            )
        } else {
            (
                format!(
                    "let smelt_items = {}; ",
                    list_read_expr(&self.operand_borrow_expr(list)?)
                        .cloned_value()
                        .tight()
                ),
                "smelt_items.into_iter().map(|smelt_item| (smelt_item.clone(), smelt_item))"
                    .to_owned(),
            )
        };
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{{ {prefix}smelt_py_extremum({candidates}, {order}, \"{name}\") }}"
            ))),
            item_ty,
        ))
    }
}
