//! Calls whose result the checker types as a primitive over an erased answer.
//!
//! ```ts
//! function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
//! const name = get({} as { name: string }, "name");
//! ```
//!
//! The one compiled `get` answers an erased value, and the checker says that this
//! call answers a `string`. Its body does not check that: the key may not be
//! there, and `return x as T[K]` says whatever its author believed.
//!
//! So the result is a *claim*: the erased value, read at the type the checker
//! gives it as a place is at the type a test left there
//! ([`Body::push_flow_narrowing`]). A use that takes any value (`??`, a test,
//! `===`, printing) reads what is there, as in JavaScript, and one that needs the
//! `string` checks it and throws a `TypeError`.
//!
//! A variable declared without a type that names a claim holds the erased value too, and its reads are
//! claims.
//!
//! Only primitives are claimed: their check looks at one value. That of a list or
//! an object would walk it at each call.

use oxc::ast::ast::{
    BindingPattern, CallExpression, ChainElement, Expression, MemberExpression, VariableDeclarator,
};
use oxc::span::GetSpan;
use smelt_hir::{
    Absence, Body, Expr, ExprKind, Span, Type, TypeId,
    type_normalize::{is_checked_at_once, peel_optional, rebuild_optional},
};

use super::ModuleBuilder;
use super::record_reads::source_span;
use crate::context::ObjectUse;

impl ModuleBuilder<'_> {
    /// Whether an answer of type `answered` that the checker types as `claimed` is
    /// a claim; see the module docs.
    pub(in crate::lowering) fn is_claim(&self, answered: TypeId, claimed: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        types.get(answered) == Some(&Type::Unknown) && is_checked_at_once(types, claimed)
    }

    /// What was answered where `value` is a claim.
    pub(in crate::lowering) fn claimed_answer(
        &self,
        value: smelt_hir::ExprId,
        body: &Body,
    ) -> Option<smelt_hir::ExprId> {
        body.flow_narrowed(value).filter(|answer| {
            self.is_claim(Self::expr_ty(body, *answer), Self::expr_ty(body, value))
        })
    }

    /// `claimed`, the type the checker gives the value of the expression at
    /// `start..end`, with room for an absence where `?.` asks for one there.
    pub(in crate::lowering) fn claim_at(
        &mut self,
        (start, end): (u32, u32),
        claimed: TypeId,
    ) -> TypeId {
        if self.optional_receivers.contains(&(start, end)) {
            rebuild_optional(&mut self.ctx.krate.types, claimed, true, true)
        } else {
            claimed
        }
    }

    /// Notes what each `?.` of the chain that ends in `element` asks the presence of.
    pub(in crate::lowering) fn note_optional_receivers(&mut self, element: &ChainElement<'_>) {
        let mut next = match element {
            ChainElement::CallExpression(call) => Some(&call.callee),
            ChainElement::TSNonNullExpression(asserted) => Some(&asserted.expression),
            member => member
                .as_member_expression()
                .map(|member| self.optional_receiver(member)),
        };
        while let Some(link) = next {
            next = match link {
                Expression::CallExpression(call) => Some(&call.callee),
                Expression::TSNonNullExpression(asserted) => Some(&asserted.expression),
                _ => link
                    .as_member_expression()
                    .map(|member| self.optional_receiver(member)),
            };
        }
    }

    /// The object of `member`, noted when the read is optional.
    fn optional_receiver<'e, 'a>(
        &mut self,
        member: &'e MemberExpression<'a>,
    ) -> &'e Expression<'a> {
        let object = member.object();
        if member.optional() {
            let span = object.without_parentheses().span();
            self.optional_receivers.insert((span.start, span.end));
        }
        object
    }

    /// The value a variable without an annotation starts with when `value` is a claim:
    /// what the call answered. The binding is a view of it at the claimed type
    /// (`super::assertion_views`), and each read makes the claim again.
    ///
    /// A binding whose claimed type has room for `undefined` holds that type: a missing
    /// value is one of its own. A property the type does not declare is not
    /// ([`Self::open_record_read`]), so what was read is held.
    pub(in crate::lowering) fn claim_held_by_binding(
        &mut self,
        declarator: &VariableDeclarator<'_>,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return value;
        };
        let claimed = Self::expr_ty(body, value);
        match self.claimed_answer(value, body) {
            Some(_) if declarator.type_annotation.is_some() => value,
            Some(answer)
                if peel_optional(&self.ctx.krate.types, claimed).1
                    && !Self::reads_open_record(answer, body) =>
            {
                body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: answer },
                    ty: claimed,
                    span: Self::body_expr_span(body, value),
                })
            }
            Some(answer) => {
                let declared = source_span(self.span(binding.span.start, binding.span.end));
                self.ctx
                    .record_reads
                    .assertion_views
                    .insert(declared, claimed);
                answer
            }
            None => value,
        }
    }

    /// Whether `answer`, that of a claim, is a read at a computed key.
    fn reads_open_record(answer: smelt_hir::ExprId, body: &Body) -> bool {
        body.expression(answer)
            .is_some_and(|read| matches!(read.kind, ExprKind::Index { .. }))
    }

    /// `value`, the result of `call`, as the claim it is, if it is one.
    pub(in crate::lowering) fn claimed_call_result(
        &mut self,
        call: &CallExpression<'_>,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let answered = Self::expr_ty(body, value);
        if self.ctx.krate.types.get(answered) != Some(&Type::Unknown) {
            return value;
        }
        match self.checker_primitive_call_type(call.span.start, call.span.end) {
            Some(claimed) if self.is_claim(answered, claimed) => {
                let claimed = self.claim_at((call.span.start, call.span.end), claimed);
                let span = self.span(call.span.start, call.span.end);
                self.claim(value, claimed, span, body)
            }
            _ => value,
        }
    }

    /// Adds the claim that `value`, the erased one of the expression at `span`, is a
    /// `claimed`. Handed on where a value is required, a missing one is named.
    pub(in crate::lowering) fn claim(
        &self,
        value: smelt_hir::ExprId,
        claimed: TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let missing = ObjectUse::HandOver(self.source_at(span)).message(Absence::Undefined);
        let claim = body.push_flow_narrowing(value, claimed, span);
        body.required_elements.insert(claim.0, missing);
        claim
    }
}
