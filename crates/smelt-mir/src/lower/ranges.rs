//! `for i in range(...)` counts instead of building the range's list.
//!
//! The frontend reads `range(...)` as the `list[int]` of its numbers, as the other
//! uses do, so a loop recognises the expression it walks and builds the runtime's
//! `SmeltPyRange`, the numbers still to come, in the list's place. It asks a `range`
//! that the program holds for them:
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

/// How a `range` is made, checked or not, and its start, stop and step.
type WrittenRange = (PyCollectionCtor, [ExprId; 3]);

impl LoweringCtx<'_> {
    /// The range a loop over `iter` walks, built at the cursor. `None` when `iter` is neither `range(...)` nor
    /// `reversed(range(...))`.
    pub(super) fn loop_range(&mut self, iter: ExprId) -> Result<Option<LoopRange>, LowerError> {
        let expr = self.hir_expr(iter)?;
        let span = expr.span;
        if let ExprKind::ListReversed { list } = expr.kind {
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
        }
        let Some(object) = self.range_read(&expr.kind)? else {
            return Ok(None);
        };
        let item_ty = match self.krate.types.get(expr.ty) {
            Some(Type::List(item)) => *item,
            _ => return Err(self.error("a range is a list of its elements", Some(span))),
        };
        let built = if let Some((ctor, bounds)) = self.written_range(object)? {
            let args = self.range_bounds(bounds, span)?;
            let range = Rvalue::PyCollectionNew { ctor, args };
            if ctor.fallible() {
                self.finish_fallible_op(self.loop_range_ty, span, range)?
            } else {
                self.assign_temp(self.loop_range_ty, span, range)?
            }
        } else {
            let receiver = self.lower_expr(object)?;
            let walk = Rvalue::PyCollectionOp {
                method: PyCollectionMethod::RangeWalk,
                receiver,
                args: Vec::new(),
            };
            self.assign_temp(self.loop_range_ty, span, walk)?
        };
        self.range_local(&built, item_ty, span).map(Some)
    }

    /// The list of the numbers of a `range(...)` that nothing else reads: `kind`
    /// lists them where the program wrote the call, and no object is made.
    pub(super) fn listed_range(
        &mut self,
        kind: &ExprKind,
        ty: TypeId,
        span: Span,
    ) -> Result<Option<Operand>, LowerError> {
        let Some(object) = self.range_read(kind)? else {
            return Ok(None);
        };
        let Some((ctor, bounds)) = self.written_range(object)? else {
            return Ok(None);
        };
        let args = self.range_bounds(bounds, span)?;
        if ctor.fallible() {
            let op = PyNumericOp::Range;
            let listed = Rvalue::PyNumericCall { op, args };
            return self.finish_fallible_op(ty, span, listed).map(Some);
        }
        let Ok([start, end, step]) = <[Operand; 3]>::try_from(args) else {
            return Err(self.error("internal: a range has three bounds", Some(span)));
        };
        self.assign_temp(ty, span, Rvalue::ListRange { start, end, step })
            .map(Some)
    }

    /// The `range` whose numbers `kind` lists.
    fn range_read(&self, kind: &ExprKind) -> Result<Option<ExprId>, LowerError> {
        let ExprKind::PyCollectionOp {
            method: PyCollectionMethod::Items,
            receiver,
            ..
        } = kind
        else {
            return Ok(None);
        };
        let is_range = match self.krate.types.get(self.hir_expr(*receiver)?.ty) {
            Some(Type::Class { name, .. }) => {
                self.krate.symbols.get(*name) == Some(smelt_stdlib::PY_RANGE_OBJECT_CLASS_NAME)
            }
            _ => false,
        };
        Ok(is_range.then_some(*receiver))
    }

    /// How `object` is made and its bounds, where it is a call of `range`.
    fn written_range(&self, object: ExprId) -> Result<Option<WrittenRange>, LowerError> {
        Ok(match &self.hir_expr(object)?.kind {
            ExprKind::PyCollectionNew { ctor, args } => <[ExprId; 3]>::try_from(args.as_slice())
                .ok()
                .map(|bounds| (*ctor, bounds)),
            _ => None,
        })
    }

    /// The values of the bounds of a range.
    fn range_bounds(
        &mut self,
        bounds: [ExprId; 3],
        span: Span,
    ) -> Result<Vec<Operand>, LowerError> {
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
        Ok(args)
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
