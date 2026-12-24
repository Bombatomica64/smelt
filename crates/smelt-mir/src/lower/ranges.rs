//! `for i in range(...)` counts instead of building the range's list.
//!
//! The frontend types `range(...)` as the `list[int]` its other uses read, so a
//! loop recognises the expression it walks and builds the runtime's
//! `SmeltPyRange`, the numbers still to come, in the list's place:
//!
//! ```text
//! numbers = range start, stop, step                 # a zero step raises here
//! while has_next numbers { i = next numbers; <body> }
//! ```
//!
//! `reversed(range(...))` is the same range read from its other end. The range
//! is built once, before the first iteration, so a body that rebinds what a
//! bound was written with changes nothing, and it may rebind `i` too.

use smelt_hir::{
    ExprId, ExprKind, PyCollectionCtor, PyCollectionMethod, PyNumericOp, Span, Type, TypeId,
};

use super::LowerError;
use super::context::LoweringCtx;
use crate::{LocalId, Operand, Place, Rvalue};

/// A range a loop walks.
pub(super) struct LoopRange {
    /// The local holding the numbers still to come.
    pub(super) local: LocalId,
    /// The type of a number.
    pub(super) item_ty: TypeId,
}

impl LoweringCtx<'_> {
    /// The range a loop over `iter` walks, built at the cursor. `None` when `iter` is neither `range(...)` nor
    /// `reversed(range(...))`.
    pub(super) fn loop_range(&mut self, iter: ExprId) -> Result<Option<LoopRange>, LowerError> {
        let expr = self.hir_expr(iter)?;
        let span = expr.span;
        let (ctor, bounds) = if let ExprKind::ListReversed { list } = expr.kind {
            let Some(forwards) = self.loop_range(list)? else {
                return Ok(None);
            };
            let backwards = Rvalue::PyCollectionOp {
                method: PyCollectionMethod::Reversed,
                receiver: Operand::Copy(Place::Local(forwards.local)),
                args: Vec::new(),
            };
            let reversed = self.assign_temp(self.loop_range_ty, span, backwards)?;
            return self
                .range_local(&reversed, forwards.item_ty, span)
                .map(Some);
        } else if let ExprKind::ListRange { start, end, step } = expr.kind {
            (PyCollectionCtor::Range, [start, end, step])
        } else if let ExprKind::PyNumericCall {
            op: PyNumericOp::Range,
            args,
        } = &expr.kind
            && let &[start, stop, step] = args.as_slice()
        {
            (PyCollectionCtor::RangeChecked, [start, stop, step])
        } else {
            return Ok(None);
        };
        let item_ty = match self.krate.types.get(expr.ty) {
            Some(Type::List(item)) => *item,
            _ => return Err(self.error("a range is a list of its elements", Some(span))),
        };
        let mut args = Vec::with_capacity(bounds.len());
        for bound in bounds {
            let value = self.lower_expr(bound)?;
            // A later bound may write the field, element or global this one reads.
            args.push(if value.place().is_some() && value.local().is_none() {
                self.assign_temp(self.hir_expr(bound)?.ty, span, Rvalue::Use(value))?
            } else {
                value
            });
        }
        let range = Rvalue::PyCollectionNew { ctor, args };
        let built = if ctor.fallible() {
            self.finish_fallible_op(self.loop_range_ty, span, range)?
        } else {
            self.assign_temp(self.loop_range_ty, span, range)?
        };
        self.range_local(&built, item_ty, span).map(Some)
    }

    /// The range built into the local `range`, of numbers of type `item_ty`.
    fn range_local(
        &self,
        range: &Operand,
        item_ty: TypeId,
        span: Span,
    ) -> Result<LoopRange, LowerError> {
        range
            .local()
            .map(|local| LoopRange { local, item_ty })
            .ok_or_else(|| self.error("internal: a range is built into a local", Some(span)))
    }
}
