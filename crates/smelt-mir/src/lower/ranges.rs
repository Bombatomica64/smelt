//! `for i in range(...)` counts instead of building the range's list.
//!
//! Python's `range` is an immutable sequence that knows its bounds, and the
//! runtime's `SmeltPyRange` is that value. The frontend types `range(...)` as
//! the `list[int]` its other uses read, so a loop recognises the expression it
//! walks and builds the range in its place:
//!
//! ```text
//! numbers = range start, stop, step                 # a zero step raises here
//! at = 0
//! while at < len numbers { i = item numbers, at; <body>; at = at + 1 }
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

impl LoweringCtx<'_> {
    /// The range a loop over `iter` walks, built at the cursor, and the type of
    /// its items. `None` when `iter` is neither `range(...)` nor
    /// `reversed(range(...))`.
    pub(super) fn loop_range(
        &mut self,
        iter: ExprId,
    ) -> Result<Option<(LocalId, TypeId)>, LowerError> {
        let expr = self.hir_expr(iter)?;
        let span = expr.span;
        let (ctor, bounds) = if let ExprKind::ListReversed { list } = expr.kind {
            let Some((forwards, item_ty)) = self.loop_range(list)? else {
                return Ok(None);
            };
            let backwards = Rvalue::PyCollectionOp {
                method: PyCollectionMethod::Reversed,
                receiver: Operand::Copy(Place::Local(forwards)),
                args: Vec::new(),
            };
            let reversed = self.assign_temp(self.loop_range_ty, span, backwards)?;
            return self.range_local(&reversed, item_ty, span).map(Some);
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

    /// The local a built range is in, with the type of its items.
    fn range_local(
        &self,
        range: &Operand,
        item_ty: TypeId,
        span: Span,
    ) -> Result<(LocalId, TypeId), LowerError> {
        range
            .local()
            .map(|local| (local, item_ty))
            .ok_or_else(|| self.error("internal: a range is built into a local", Some(span)))
    }
}
