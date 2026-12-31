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
//! So it is where the source names the type at the call alone (`get<string>(o, k)` of a
//! `get<T>(o: object, k: string): T`, [`ModuleBuilder::is_claimed_by_caller`]), and where
//! such an answer is awaited.
//!
//! So the result is a *claim*: the erased value, read at the type the checker
//! gives it as a place is at the type a test left there
//! ([`Body::push_flow_narrowing`]). A use that takes any value (`??`, a test,
//! `===`, printing) reads what is there, as in JavaScript, and one that needs the
//! `string` checks it and throws a `TypeError`.
//!
//! A variable that starts with a claim holds the erased value too, unless it is declared as
//! anything else, and its reads are claims.
//!
//! Only primitives are claimed: their check looks at one value. That of a list or
//! an object would walk it at each call.

use std::collections::HashMap;

use oxc::ast::ast::{
    BindingPattern, ChainElement, Expression, MemberExpression, VariableDeclarator,
};
use oxc::span::GetSpan;
use smelt_hir::{
    Absence, Body, Expr, ExprKind, Item, ItemId, Span, Type, TypeId,
    type_normalize::{is_checked_at_once, peel_optional, rebuild_optional},
};

use super::ModuleBuilder;
use super::body_arena::BodyArena;
use super::peel::{Wrappers, peel};
use super::record_reads::source_span;
use crate::SmeltError;
use crate::context::ObjectUse;

impl ModuleBuilder<'_> {
    /// Whether an answer of type `answered` that the checker types as `claimed` is
    /// a claim; see the module docs. One of a `T | undefined`, or after `?.`, may be absent.
    pub(in crate::lowering) fn is_claim(&self, answered: TypeId, claimed: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        types.get(peel_optional(types, answered).0) == Some(&Type::Unknown)
            && is_checked_at_once(types, claimed)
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

    /// The value a variable starts with when `value` is a claim: what the call answered,
    /// unless the variable is declared as anything else (`annotated_ty`). The binding is a view of it at the claimed type
    /// (`super::assertion_views`), and each read makes the claim again.
    ///
    /// A binding whose claimed type has room for `undefined` holds that type: a missing
    /// value is one of its own. A property the type does not declare is not
    /// ([`Self::open_record_read`]), and nothing but the caller may say that the answer has
    /// the type, so what was read or answered is held there.
    pub(in crate::lowering) fn claim_held_by_binding(
        &mut self,
        (declarator, annotated_ty): (&VariableDeclarator<'_>, Option<TypeId>),
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return value;
        };
        let claimed = Self::expr_ty(body, value);
        match self.claimed_answer(value, body) {
            Some(_) if annotated_ty.is_some() => value,
            Some(answer) if !self.is_held_as_answered((value, answer), body) => {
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

    /// The erased value under `value`, when that is a written cast to a primitive. A `const`
    /// that starts with one holds it ([`Self::note_cast_view`]).
    ///
    /// Not under one of a property that must be present, which the declaration checks.
    pub(in crate::lowering) fn primitive_cast(
        &self,
        value: smelt_hir::ExprId,
        body: &Body,
    ) -> Option<smelt_hir::ExprId> {
        let ExprKind::UnknownCast {
            value: held,
            target,
        } = body.expression(value)?.kind
        else {
            return None;
        };
        (body.written_cast(value) == Some(held)
            && is_checked_at_once(&self.ctx.krate.types, target))
        .then_some(held)
    }

    /// `value`, where a `const` holds it, with its absence when it is a written cast to a
    /// type without one: `null as unknown as number[]` throws where the program uses the
    /// list, and not where it names it.
    ///
    /// Not where what `init` casts has a type that says it is there, nor for a class
    /// without a layout, whose cast converts nothing.
    pub(in crate::lowering) fn cast_or_absent(
        &mut self,
        init: &Expression<'_>,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let under = peel(init, Wrappers::Casts).span();
        let held = body.written_cast(value).filter(|_| {
            !self.admits_absent(ty)
                && !self.is_layoutless_class(ty)
                && !self.checker_types_as_present(under.start, under.end)
        });
        let Some(held) = held else {
            return value;
        };
        let kept = self.cast_with_absence(value, held, body);
        self.note_asserted_present(kept, body);
        kept
    }

    /// Makes the binding at `declared` a view of an erased value cast to `target`
    /// (`super::assertion_views`): each read casts it.
    pub(in crate::lowering) fn note_cast_view(&mut self, declared: Span, target: TypeId) {
        let views = &mut self.ctx.record_reads;
        views.assertion_views.insert(source_span(declared), target);
        views.cast_views.insert(source_span(declared));
    }

    /// Whether `local` holds the erased value of a cast to a primitive
    /// ([`Self::note_cast_view`]).
    pub(in crate::lowering) fn is_cast_view(&self, local: smelt_hir::LocalId, body: &Body) -> bool {
        body.local_at(local).is_some_and(|decl| {
            self.declares_cast_view(decl.span)
                && self.ctx.krate.types.get(decl.ty) == Some(&Type::Unknown)
        })
    }

    /// Whether the binding at `declared` was noted as a view of a cast value
    /// ([`Self::note_cast_view`]).
    pub(in crate::lowering) fn declares_cast_view(&self, declared: Span) -> bool {
        self.ctx
            .record_reads
            .cast_views
            .contains(&source_span(declared))
    }

    /// Whether a binding of `value`, a claim of what `answer` is, holds `answer`
    /// ([`Self::claim_held_by_binding`]).
    fn is_held_as_answered(
        &self,
        (value, answer): (smelt_hir::ExprId, smelt_hir::ExprId),
        body: &Body,
    ) -> bool {
        !peel_optional(&self.ctx.krate.types, Self::expr_ty(body, value)).1
            || self
                .claimed_by_caller
                .contains(&Self::body_expr_span(body, value))
            || body
                .expression(answer)
                .is_some_and(|read| matches!(read.kind, ExprKind::Index { .. }))
    }

    /// Notes that the expression at `whole` answers what the one at `part` does, if only
    /// the caller says what type that has.
    pub(in crate::lowering) fn claimed_as(&mut self, part: Span, whole: Span) {
        if self.claimed_by_caller.contains(&part) {
            self.claimed_by_caller.insert(whole);
        }
    }

    /// The value that the slot `item` of a module `const` starts with, where
    /// [`Self::view_claim_in_slot`] made it a view of a claim on `init`: the erased one, as a local holds it ([`Self::claim_held_by_binding`]).
    ///
    /// `init` may call a generic function whose instance was not lowered when the
    /// slot was declared, and answers what it claimed. The slot is no view then: it has
    /// that type, and so do the reads lowered since ([`Self::settle_slot_reads`]).
    pub(in crate::lowering) fn claim_held_by_slot(
        &mut self,
        (item, claimed): (ItemId, TypeId),
        init: &Expression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression_with_hint(init, body, None)?;
        if let Some(answer) = self.claimed_answer(value, body) {
            return Ok(answer);
        }
        if Self::expr_ty(body, value) == claimed {
            self.set_slot_type(item, claimed);
            self.ctx.assertion_view_slots.remove(&item);
            self.settled_slots.insert(item, claimed);
        }
        Ok(value)
    }

    /// Reads the slots that turned out to have a type
    /// ([`Self::claim_held_by_slot`]) at it, in the bodies from `first` on.
    pub(in crate::lowering) fn settle_slot_reads(&mut self, first: usize) {
        let settled = std::mem::take(&mut self.settled_slots);
        if settled.is_empty() {
            return;
        }
        let types = &self.ctx.krate.types;
        for body in self.ctx.krate.bodies.iter_mut().skip(first) {
            let reads: Vec<_> = body
                .exprs
                .iter()
                .zip(0..)
                .filter_map(|(own, index)| match own.kind {
                    ExprKind::GlobalGet { item }
                        if types.get(peel_optional(types, own.ty).0) == Some(&Type::Unknown) =>
                    {
                        Some((smelt_hir::ExprId(index), *settled.get(&item)?))
                    }
                    _ => None,
                })
                .collect();
            let narrowed: HashMap<_, _> = reads
                .into_iter()
                .map(|(held, ty)| (held, body.narrow_from(held, ty)))
                .collect();
            if narrowed.is_empty() {
                continue;
            }
            // A claim of such a read is the read.
            for claim in &mut body.exprs {
                if let ExprKind::TypeAssert { value } = &mut claim.kind {
                    *value = narrowed.get(value).copied().unwrap_or(*value);
                }
            }
        }
    }

    /// Gives the module slot `item` the type `ty`.
    fn set_slot_type(&mut self, item: ItemId, ty: TypeId) {
        let slot = usize::try_from(item.0)
            .ok()
            .and_then(|index| self.ctx.krate.items.get_mut(index));
        if let Some(Item::MutableGlobal(slot)) = slot {
            slot.ty = ty;
        }
    }

    /// Makes `item`, the slot of a module `const` recorded as a `recorded` whose
    /// initializer is `init`, a view if that is a claim.
    pub(in crate::lowering) fn view_claim_in_slot(
        &mut self,
        item: ItemId,
        recorded: TypeId,
        init: &Expression<'_>,
    ) {
        let types = &self.ctx.krate.types;
        if types.get(peel_optional(types, recorded).0) != Some(&Type::Unknown)
            && !is_checked_at_once(types, recorded)
        {
            return;
        }
        let mut probe = Body::new(None, self.expression_span(init));
        let mark = self.speculation_mark(&probe);
        let held = self
            .expression_with_hint(init, &mut probe, None)
            .ok()
            .and_then(|value| {
                let claimed = Self::expr_ty(&probe, value);
                let answer = self.claimed_answer(value, &probe)?;
                ((recorded == claimed || self.is_claim(recorded, claimed))
                    && self.is_held_as_answered((value, answer), &probe))
                .then(|| (Self::expr_ty(&probe, answer), claimed))
            });
        self.roll_back_to(mark, &mut probe);
        if let Some((answered, claimed)) = held {
            self.set_slot_type(item, answered);
            self.ctx.assertion_view_slots.insert(item, claimed);
        }
    }

    /// [`Self::claimed_result`] of `value`, what `call`, or an `await` of it, answered at
    /// `at`.
    pub(in crate::lowering) fn claimed_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        at: oxc::span::Span,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        self.open_answer(value, body);
        let claim = self.claimed_result(at, value, body);
        if claim != value && self.names_its_answer(call) {
            let at = self.span(at.start, at.end);
            self.claimed_by_caller.insert(at);
        }
        claim
    }

    /// `value`, the result of the call or the `await` at `at`, as the claim it is, if it is
    /// one.
    pub(in crate::lowering) fn claimed_result(
        &mut self,
        at: oxc::span::Span,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let answered = Self::expr_ty(body, value);
        let present = peel_optional(&self.ctx.krate.types, answered).0;
        if self.ctx.krate.types.get(present) != Some(&Type::Unknown) {
            return value;
        }
        match self.checker_primitive_call_type(at.start, at.end) {
            Some(claimed) if self.is_claim(answered, claimed) => {
                let claimed = self.claim_at((at.start, at.end), claimed);
                let span = self.span(at.start, at.end);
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
