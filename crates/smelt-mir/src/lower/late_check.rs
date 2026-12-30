//! Receivers JavaScript checks late.
//!
//! In `x[key()] = value()` an absent `x` throws only at the store: `x` is read,
//! `key()` and `value()` run, and the write then finds nothing to write to. A
//! read `x[key()]` runs `key()` first likewise. The frontend marks such a
//! receiver with [`ExprKind::PresentValue`]; here its value is held while the
//! rest runs, and tested after. Where nothing in between can be observed, the
//! receiver is tested where it is read, which needs no copy.

use smelt_hir::{AbsentMessage, ExprId, ExprKind, Span, Type, TypeId};

use super::{LowerError, LoweringCtx};
use crate::{Operand, Place, Rvalue, Statement};

/// A receiver that was read and is still to be tested.
struct HeldReceiver {
    /// The value read, with its absent cases.
    value: Operand,
    /// The type of the present value.
    ty: TypeId,
    /// Where the receiver is.
    span: Span,
    /// The messages of the `TypeError` an absent one throws.
    message: AbsentMessage,
}

/// The operands of a read `receiver[index]`.
pub(super) struct IndexedReceiver {
    /// The object read from, tested where it may be absent.
    pub(super) receiver: Operand,
    /// The key.
    pub(super) index: Operand,
}

impl LoweringCtx<'_> {
    /// The value assigned to `target`, converted where a `try` needs to see the
    /// conversion fail.
    pub(super) fn lower_assigned_value(
        &mut self,
        target: ExprId,
        value: ExprId,
    ) -> Result<Operand, LowerError> {
        let assigned = self.lower_expr(value)?;
        let info = self.hir_expr(value)?;
        let (from, span) = (info.ty, info.span);
        let to = self.hir_expr(target)?.ty;
        self.erased_conversion_in_try(assigned, from, to, span)
    }

    /// Lower `target = value` where the object written to may be absent and the
    /// key or the value runs code. Answers whether it did.
    ///
    /// The object is a shared handle (a class written through a field or a key is
    /// one, and so are a list and a record), so the write reaches it through the
    /// held copy. Nothing is stored back: the code that ran may have put
    /// another object in its place (`tail!.next = tail = node`).
    pub(super) fn lower_late_checked_assign(
        &mut self,
        target: ExprId,
        value: ExprId,
    ) -> Result<bool, LowerError> {
        let mut target_expr = self.hir_expr(target)?.clone();
        // What a place is said to hold does not move it (`lower_place`).
        while let ExprKind::TypeAssert { value: place }
        | ExprKind::UnknownCast { value: place, .. } = target_expr.kind
        {
            target_expr = self.hir_expr(place)?.clone();
        }
        let (receiver, key) = if let ExprKind::Field { receiver, .. } = target_expr.kind {
            (receiver, None)
        } else if let ExprKind::Index { receiver, index } = target_expr.kind {
            (receiver, Some(index))
        } else {
            return Ok(false);
        };
        let receiver_ty = self.hir_expr(receiver)?.ty;
        let is_handle = match self.krate.types.get(receiver_ty) {
            Some(Type::Class { .. } | Type::List(_) | Type::Dict(..)) => {
                crate::shared_storage::is_shared_handle(&self.krate.types, receiver_ty)
            }
            _ => false,
        };
        let runs_code = !self.evaluates_silently(value)?
            || match key {
                Some(key_expr) => !self.evaluates_silently(key_expr)?,
                None => false,
            };
        if !is_handle || !runs_code {
            return Ok(false);
        }
        let Some(held) = self.hold_receiver(receiver)? else {
            return Ok(false);
        };
        let key_operand = key.map(|key_expr| self.lower_expr(key_expr)).transpose()?;
        let assigned = self.lower_assigned_value(target, value)?;
        let present = self.check_held_receiver(held)?;
        let base = self.materialize_operand_local(present, receiver_ty, target_expr.span)?;
        let place = match (target_expr.kind, key_operand) {
            (ExprKind::Field { field, .. }, _) => Place::Field { base, field },
            (_, Some(index)) => Place::Index {
                base,
                index: Box::new(index),
                negative: self.negative_index_policy(target_expr.span),
                bounds: crate::IndexBounds::Total,
            },
            _ => return Ok(false),
        };
        let checked = self.checked_list_store(place, target_expr.span)?;
        self.block_mut()?.statements.push(Statement::AssignPlace {
            place: checked,
            value: Rvalue::Use(assigned),
        });
        Ok(true)
    }

    /// The receiver and the key of a read `receiver[index]`, evaluated in order.
    pub(super) fn lower_indexed_receiver(
        &mut self,
        receiver: ExprId,
        index: ExprId,
    ) -> Result<IndexedReceiver, LowerError> {
        if !self.evaluates_silently(index)?
            && let Some(held) = self.hold_receiver(receiver)?
        {
            let key = self.lower_expr(index)?;
            return Ok(IndexedReceiver {
                receiver: self.check_held_receiver(held)?,
                index: key,
            });
        }
        Ok(IndexedReceiver {
            receiver: self.lower_expr(receiver)?,
            index: self.lower_expr(index)?,
        })
    }

    /// Read `receiver` without testing it, when it is a value that has to be
    /// present.
    fn hold_receiver(&mut self, receiver: ExprId) -> Result<Option<HeldReceiver>, LowerError> {
        let expr = self.hir_expr(receiver)?.clone();
        let ExprKind::PresentValue { value, message } = expr.kind else {
            return Ok(None);
        };
        let value_ty = self.hir_expr(value)?.ty;
        let read = self.lower_expr(value)?;
        Ok(Some(HeldReceiver {
            value: self.assign_temp(value_ty, expr.span, Rvalue::Use(read))?,
            ty: expr.ty,
            span: expr.span,
            message,
        }))
    }

    /// The present value of `held`, or the `TypeError` of its absence.
    fn check_held_receiver(&mut self, held: HeldReceiver) -> Result<Operand, LowerError> {
        let HeldReceiver {
            value,
            ty,
            span,
            message,
        } = held;
        self.place_callback_op(ty, span, Rvalue::PresentValue { value, message })
    }

    /// Whether nothing can tell when `expr` is evaluated: it calls no source
    /// code and cannot throw.
    fn evaluates_silently(&self, expr: ExprId) -> Result<bool, LowerError> {
        let kind = &self.hir_expr(expr)?.kind;
        if let ExprKind::ListLit(items) | ExprKind::TupleLit(items) | ExprKind::SetLit(items) = kind
        {
            return self.all_evaluate_silently(items.iter().copied());
        }
        if let ExprKind::DictLit(entries) = kind {
            return self.all_evaluate_silently(
                entries.iter().flat_map(|entry| <[ExprId; 2]>::from(*entry)),
            );
        }
        if let ExprKind::Field { receiver, field } = kind {
            return Ok(self.getter_function_of_field(*receiver, *field).is_none()
                && self.evaluates_silently(*receiver)?);
        }
        self.argument_runs_no_code(expr)
    }

    /// [`Self::evaluates_silently`] for each of `exprs`.
    fn all_evaluate_silently(
        &self,
        exprs: impl IntoIterator<Item = ExprId>,
    ) -> Result<bool, LowerError> {
        for expr in exprs {
            if !self.evaluates_silently(expr)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
