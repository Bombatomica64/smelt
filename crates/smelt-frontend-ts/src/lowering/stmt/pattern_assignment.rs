//! Assignments to a pattern: `[a, b = 1] = xs`, `({ a, ...rest } = o)`.
//!
//! JavaScript evaluates the right side once, then reads and stores one element
//! after the other, so a later element sees the stores of the earlier ones
//! (`[i, xs[i]] = [1, 5]`) while a swap (`[a, b] = [b, a]`) does not. The value
//! is held by a compiler local, and each element becomes one ordinary store. The
//! reads, the defaults and the rest elements are those of a declaration
//! ([`super::destructuring`]).

use oxc::ast::ast::{
    AssignmentExpression, AssignmentOperator, AssignmentTarget, AssignmentTargetMaybeDefault,
    AssignmentTargetProperty, Expression, IdentifierReference,
};
use oxc::span::GetSpan;
use smelt_hir::{BlockId, Body, Expr, ExprId, ExprKind, LocalDecl, Pattern, Stmt};

use super::destructuring::PatternDefault;
use crate::SmeltError;
use crate::context::ObjectUse;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;

/// What an element of a pattern stores into.
#[derive(Clone, Copy)]
enum ElementTarget<'e, 'a> {
    /// A place, or a pattern of its own.
    Target(&'e AssignmentTarget<'a>),
    /// The variable of a shorthand property, `{ a }`.
    Name(&'e IdentifierReference<'a>),
}

/// The pattern `target` is, or nothing for a place.
const fn is_pattern(target: &AssignmentTarget<'_>) -> bool {
    matches!(
        target,
        AssignmentTarget::ArrayAssignmentTarget(_) | AssignmentTarget::ObjectAssignmentTarget(_)
    )
}

impl ModuleBuilder<'_> {
    /// Lower an assignment to a pattern as statements of `block`; `false` for an
    /// assignment to a place.
    pub(in crate::lowering) fn pattern_assignment_statement(
        &mut self,
        assign: &AssignmentExpression<'_>,
        body: &mut Body,
        block: BlockId,
    ) -> Result<bool, SmeltError> {
        if assign.operator != AssignmentOperator::Assign || !is_pattern(&assign.left) {
            return Ok(false);
        }
        let value = self.expression(&assign.right, body)?;
        self.assign_pattern(&assign.left, value, body, block)?;
        Ok(true)
    }

    /// Lower an assignment to a pattern whose value is read. It is the right
    /// side, whatever the pattern took from it.
    pub(super) fn pattern_assignment_value(
        &mut self,
        assign: &AssignmentExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        if assign.operator != AssignmentOperator::Assign || !is_pattern(&assign.left) {
            return Ok(None);
        }
        let span = self.span(assign.span.start, assign.span.end);
        let block = body.push_block(span);
        let held = self.with_stmt_block(block, |this| {
            let value = this.expression(&assign.right, body)?;
            let held = this.held_pattern_value(value, body, block);
            this.assign_pattern(&assign.left, held, body, block)?;
            Ok::<_, SmeltError>(held)
        })?;
        if let Some(entry) = body.block_at_mut(block) {
            entry.tail = Some(held);
        }
        let ty = Self::expr_ty(body, held);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        })))
    }

    /// `value` in a local of its own, which each element reads.
    fn held_pattern_value(&mut self, value: ExprId, body: &mut Body, block: BlockId) -> ExprId {
        let ty = Self::expr_ty(body, value);
        let span = Self::body_expr_span(body, value);
        let local = body.push_local(LocalDecl {
            name: Some(self.intern_synthesized_name("__smelt_destructure")),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }

    /// Store the parts of `value` that the pattern `target` names.
    fn assign_pattern(
        &mut self,
        target: &AssignmentTarget<'_>,
        value: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        if let AssignmentTarget::ArrayAssignmentTarget(array) = target {
            let present = self.present_value(value, &ObjectUse::Iterate, body);
            let count = array.rest.is_none().then_some(array.elements.len());
            let items = self.pattern_items(present, count, array.span, body, block)?;
            let held = self.held_pattern_value(items, body, block);
            for (index, element) in array.elements.iter().enumerate() {
                let Some(element) = element else {
                    continue;
                };
                let (element_target, default) = Self::element_parts(element);
                let read =
                    self.pattern_item(held, index, element.span(), default.is_some(), body)?;
                self.assign_element(element_target, read, default, body, block)?;
            }
            if let Some(rest) = &array.rest {
                let read = self.pattern_rest_items(held, array.elements.len(), rest.span, body)?;
                self.assign_element(ElementTarget::Target(&rest.target), read, None, body, block)?;
            }
            return Ok(());
        }
        let AssignmentTarget::ObjectAssignmentTarget(object) = target else {
            return self.assign_element(ElementTarget::Target(target), value, None, body, block);
        };
        let present = self.present_value(value, &ObjectUse::Destructure, body);
        let held = self.held_pattern_value(present, body, block);
        let mut omitted_keys = Vec::new();
        for property in &object.properties {
            let (read, omitted_key, element_target, default) = match property {
                AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(shorthand) => {
                    let (read, key) =
                        self.pattern_named_property(held, &shorthand.binding, body)?;
                    let default = shorthand.init.as_ref().map(|right| PatternDefault {
                        target: shorthand.binding.span,
                        right,
                        span: shorthand.span,
                    });
                    (read, key, ElementTarget::Name(&shorthand.binding), default)
                }
                AssignmentTargetProperty::AssignmentTargetPropertyProperty(keyed) => {
                    let (read, key) =
                        self.pattern_property(held, &keyed.name, keyed.computed, keyed.span, body)?;
                    let (element_target, default) = Self::element_parts(&keyed.binding);
                    (read, key, element_target, default)
                }
            };
            omitted_keys.push(omitted_key);
            self.assign_element(element_target, read, default, body, block)?;
        }
        if let Some(rest) = &object.rest {
            let read = self.pattern_rest_record(held, &omitted_keys, body, block);
            self.assign_element(ElementTarget::Target(&rest.target), read, None, body, block)?;
        }
        Ok(())
    }

    /// What `element` stores into, and its default.
    fn element_parts<'e, 'a>(
        element: &'e AssignmentTargetMaybeDefault<'a>,
    ) -> (ElementTarget<'e, 'a>, Option<PatternDefault<'e, 'a>>) {
        if let AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(defaulted) = element {
            let right: &'e Expression<'a> = &defaulted.init;
            let default = PatternDefault {
                target: defaulted.binding.span(),
                right,
                span: defaulted.span,
            };
            return (ElementTarget::Target(&defaulted.binding), Some(default));
        }
        (ElementTarget::Target(element.to_assignment_target()), None)
    }

    /// Store `read`, or `default` where it is `undefined`, into `target`.
    fn assign_element(
        &mut self,
        target: ElementTarget<'_, '_>,
        read: ExprId,
        default: Option<PatternDefault<'_, '_>>,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        let value = if let Some(default) = default {
            let read_ty = Self::expr_ty(body, read);
            self.value_or_default(Some(read), &default, Some(read_ty), body, block)?
        } else {
            read
        };
        if let ElementTarget::Target(pattern) = target
            && is_pattern(pattern)
        {
            return self.assign_pattern(pattern, value, body, block);
        }
        let span = Self::body_expr_span(body, value);
        let global = match target {
            ElementTarget::Target(place) => self.assignment_target_mutable_global(place),
            ElementTarget::Name(name) => self.unbound_mutable_global(name.name.as_str()),
        };
        if let Some(global) = global {
            let ty = Self::expr_ty(body, value);
            let store = self.static_target_store(global, value, ty, span, body)?;
            body.push_stmt_to_block(block, Stmt::Expr(store));
            return Ok(());
        }
        let place = match target {
            ElementTarget::Target(place) => self.assignment_target_expr(place, body)?,
            ElementTarget::Name(name) => self.identifier_expression(
                name.name.as_str(),
                name.span.start,
                name.span.end,
                body,
            )?,
        };
        let store = self.store_statement(place, value, body);
        body.push_stmt_to_block(block, store);
        let stored_ty = Self::expr_ty(body, value);
        match target {
            ElementTarget::Target(written) => {
                self.apply_assignment_observed_type(written, stored_ty, body);
            }
            ElementTarget::Name(name) => {
                self.apply_name_observed_type(name.name.as_str(), stored_ty, body);
            }
        }
        Ok(())
    }
}
