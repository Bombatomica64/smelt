//! Refusing a write into a tuple held INSIDE a module binding's literal
//! (`conf.pair[0] = v`, `conf.pair.reverse()`).
//!
//! A tuple is a value in the generated Rust: the write lands in the binding,
//! but another name for the tuple (`const held = conf.pair`) keeps the old
//! element, where JavaScript has one array under both names. Every other
//! container on the way is a shared handle or belongs to the binding alone.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena as _;
use oxc::ast::ast::{CallExpression, Expression};
use oxc::span::GetSpan as _;
use smelt_hir::{Body, ExprId, ExprKind, Span, Type};

impl ModuleBuilder<'_> {
    /// Refuse the write of an element of `container`, when that is a tuple
    /// inside a binding of [`crate::context::HirCtx::nested_written_globals`].
    pub(in crate::lowering) fn refuse_tuple_write_inside_binding(
        &self,
        container: ExprId,
        span: Span,
        body: &Body,
    ) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let present =
            smelt_hir::type_normalize::peel_optional(types, Self::expr_ty(body, container)).0;
        if !matches!(types.get(present), Some(Type::Tuple(_))) {
            return Ok(());
        }
        let mut place = container;
        let mut inside = false;
        while let Some(expr) = body.expr_at(place) {
            place = match &expr.kind {
                // An assertion names the same place.
                ExprKind::TypeAssert { value }
                | ExprKind::UnknownCast { value, .. }
                | ExprKind::PresentValue { value, .. } => *value,
                ExprKind::Field { receiver, .. }
                | ExprKind::Index { receiver, .. }
                | ExprKind::OptionalField { receiver, .. }
                | ExprKind::OptionalIndex { receiver, .. }
                | ExprKind::TupleIndex {
                    tuple: receiver, ..
                } => {
                    inside = true;
                    *receiver
                }
                ExprKind::GlobalGet { item }
                    if inside && self.ctx.nested_written_globals.contains(item) =>
                {
                    return Err(SmeltError::unsupported(
                        span,
                        "a tuple inside a module binding is written in place, and a tuple is \
                         not shared with the other names the program gives it",
                    ));
                }
                _ => return Ok(()),
            };
        }
        Ok(())
    }

    /// [`Self::refuse_tuple_write_inside_binding`] for the element a lowered
    /// assignment target names.
    pub(in crate::lowering) fn refuse_tuple_element_target(
        &self,
        target: ExprId,
        span: Span,
        body: &Body,
    ) -> Result<(), SmeltError> {
        match body.expr_at(target).map(|expr| &expr.kind) {
            Some(
                ExprKind::TupleIndex {
                    tuple: container, ..
                }
                | ExprKind::Index {
                    receiver: container,
                    ..
                }
                | ExprKind::OptionalIndex {
                    receiver: container,
                    ..
                },
            ) => self.refuse_tuple_write_inside_binding(*container, span, body),
            _ => Ok(()),
        }
    }

    /// [`Self::refuse_tuple_write_inside_binding`] for the receiver of an array
    /// method that changes it (`conf.pair.reverse()`). The receiver is lowered
    /// only to be looked at, and what that adds is discarded.
    pub(in crate::lowering) fn refuse_tuple_mutator_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        if self.ctx.nested_written_globals.is_empty() || Self::list_mutator_op(call).is_none() {
            return Ok(());
        }
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(());
        };
        let receiver_span = member.object.span();
        let span = self.span(receiver_span.start, receiver_span.end);
        self.speculate_statements(span, body, |this, probe| {
            let receiver = this.expression(&member.object, probe)?;
            this.refuse_tuple_write_inside_binding(receiver, span, probe)?;
            Ok(None::<()>)
        })?;
        Ok(())
    }
}
