//! A method that strings and arrays both have, called on a union of the two.
//!
//! `value.slice(1)` on a `string | number[]` is two operations: which one runs
//! is a question of the value, and what each answers is known. So the call is
//! lowered once per arm, on the value read as that arm, and the arm the value
//! holds is asked at run time ([`ModuleBuilder::union_arm_chain`]):
//!
//! ```text
//! if value is a string { value.slice(1) } else { value.slice(1) }
//! ```
//!
//! A handler of the name alone would take every value for the one kind it
//! knows.

use oxc::ast::ast::{CallExpression, Expression};
use smelt_hir::{Body, Expr, ExprId, ExprKind, Type, TypeId, UnknownKind, type_normalize};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::union_member_read::ArmGuard;

impl ModuleBuilder<'_> {
    /// Lower `call` once per arm of its receiver's type, a union of strings,
    /// arrays and at most one other kind of value (the module documentation).
    ///
    /// `None`, with nothing lowered, for any other call, and where an arm's own
    /// call has no typed lowering.
    pub(in crate::lowering) fn string_or_list_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let name = member.property.name.as_str();
        if smelt_stdlib::erased_string_prototype_method(name).is_none()
            || smelt_stdlib::erased_array_prototype_method(name).is_none()
            || self.imported_utility_object(&member.object)
        {
            return Ok(None);
        }
        let known = self.static_receiver_type(&member.object, body);
        if known.is_some_and(|ty| self.string_or_list_arms(ty).is_none()) {
            return Ok(None);
        }
        let span = self.span(call.span.start, call.span.end);
        let blocks = body.blocks.len();
        let lowered = self.speculate(body, |this, body| {
            let block = body.push_block(span);
            let value = this.with_stmt_block(block, |this| {
                // A receiver with no value (a namespace) has no arms either.
                let Ok(receiver) = this.expression(&member.object, body) else {
                    return Ok(None);
                };
                let Some(arms) = this.string_or_list_arms(Self::expr_ty(body, receiver)) else {
                    return Ok(None);
                };
                this.call_per_arm(call, &member.object, (receiver, arms), span, body)
            })?;
            Ok(value.map(|value| Self::block_value(block, value, span, body)))
        })?;
        if lowered.is_none() {
            // Only the discarded expressions named the blocks made since.
            body.blocks.truncate(blocks);
        }
        Ok(lowered)
    }

    /// The arms of the union `ty`, each with the test that selects it, the one
    /// without a test last. `None` unless a string and an array are among them
    /// and every arm but the last has a test of its own.
    fn string_or_list_arms(&self, ty: TypeId) -> Option<Vec<(TypeId, ArmGuard)>> {
        let types = &self.ctx.krate.types;
        // An absent receiver ends the call before this one
        // (`optional_builtin_receiver_call`), so only a present one gets here.
        let Some(Type::Union(arms)) = types.get(type_normalize::peel_optional(types, ty).0) else {
            return None;
        };
        let mut guarded: Vec<_> = arms
            .iter()
            .map(|&arm| (arm, self.union_arm_guard(arm)))
            .collect();
        let count = |wanted: fn(&ArmGuard) -> bool| {
            guarded.iter().filter(|(_, guard)| wanted(guard)).count()
        };
        let strings = count(|guard| matches!(guard, ArmGuard::Kind(UnknownKind::String)));
        let lists = count(|guard| matches!(guard, ArmGuard::Kind(UnknownKind::Array)));
        let untested = count(|guard| matches!(guard, ArmGuard::None));
        if strings != 1 || lists != 1 || untested > 1 {
            return None;
        }
        guarded.sort_by_key(|(_, guard)| u8::from(matches!(guard, ArmGuard::None)));
        Some(guarded)
    }

    /// `call` on the value `receiver` of its node `object`, lowered for each of
    /// `arms` with that node answering the value read as the arm.
    fn call_per_arm(
        &mut self,
        call: &CallExpression<'_>,
        object: &Expression<'_>,
        (receiver, arms): (ExprId, Vec<(TypeId, ArmGuard)>),
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let receiver_ty = Self::expr_ty(body, receiver);
        let union_ty = type_normalize::peel_optional(&self.ctx.krate.types, receiver_ty).0;
        let held = self.stored_in_local("smelt_string_or_list", receiver, span, body);
        let mut values = Vec::with_capacity(arms.len());
        let mut answers = Vec::with_capacity(arms.len());
        for (arm_ty, guard) in arms {
            let lowered = self.lower_conditional_arm(body, span, |this, body| {
                let read = Self::union_read(held, union_ty, span, body);
                let arm = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: read },
                    ty: arm_ty,
                    span,
                });
                let temp = this.stored_in_local("smelt_arm", arm, span, body);
                let pinned = this.pinned_nodes.len();
                this.pinned_nodes
                    .push((std::ptr::from_ref(object).addr(), temp, arm_ty));
                let lowered = this.call_expression(call, body);
                this.pinned_nodes.truncate(pinned);
                lowered
            });
            let Ok(lowered) = lowered else {
                return Ok(None);
            };
            let answer = Self::expr_ty(body, lowered);
            if self.ctx.krate.types.get(answer) == Some(&Type::Unknown) {
                return Ok(None);
            }
            answers.push(answer);
            values.push((guard, lowered));
        }
        let Some(result_ty) = self.union_of_arm_types(&answers) else {
            return Ok(None);
        };
        let read = Self::union_read(held, union_ty, span, body);
        Ok(self.union_arm_chain(read, values, result_ty, span, body))
    }

    /// A read of the union held in `local`.
    fn union_read(
        local: smelt_hir::LocalId,
        ty: TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> ExprId {
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }
}
