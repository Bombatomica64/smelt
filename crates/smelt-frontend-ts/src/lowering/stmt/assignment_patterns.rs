//! Assignment patterns: `[a, b = 1, ...rest] = value` and
//! `({ x: this.x, ...rest } = value)`, lowered to one store per target.
//!
//! A pattern reads its value exactly as a declaration's does (`destructuring`);
//! only what it does with each part differs. The stores run one by one, left to
//! right, each before the next part's target and default are evaluated, so in
//! `[i, xs[i]] = pair` the second target is found at the new `i`.

use crate::SmeltError;
use crate::context::ObjectUse;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::stmt::destructuring::{PatternDefault, PatternKey};
use oxc::ast::ast::{
    ArrayAssignmentTarget, AssignmentExpression, AssignmentTarget, AssignmentTargetMaybeDefault,
    AssignmentTargetProperty, Expression, IdentifierReference, ObjectAssignmentTarget,
};
use oxc::span::GetSpan;
use oxc::syntax::operator::AssignmentOperator;
use smelt_hir::{
    BlockId, Body, Expr, ExprId, ExprKind, LocalDecl, LocalId, Pattern, Span, Stmt, Type,
};

/// Where a pattern stores one part of its value.
#[derive(Clone, Copy)]
enum PatternTarget<'target, 'ast> {
    /// A place or a nested pattern, as written.
    Written(&'target AssignmentTarget<'ast>),
    /// The variable `{ name }` names.
    Name(&'target IdentifierReference<'ast>),
}

impl GetSpan for PatternTarget<'_, '_> {
    fn span(&self) -> oxc::span::Span {
        match self {
            Self::Written(target) => target.span(),
            Self::Name(name) => name.span,
        }
    }
}

/// The default a pattern gives a target, and the span of the two together.
type TargetDefault<'target, 'ast> = Option<(&'target Expression<'ast>, oxc::span::Span)>;

impl ModuleBuilder<'_> {
    /// Whether `target` is a pattern rather than a place.
    pub(in crate::lowering) const fn is_assignment_pattern(target: &AssignmentTarget<'_>) -> bool {
        matches!(
            target,
            AssignmentTarget::ArrayAssignmentTarget(_)
                | AssignmentTarget::ObjectAssignmentTarget(_)
        )
    }

    /// Lower `pattern = value` as a statement; `false` for any other target.
    pub(in crate::lowering) fn pattern_assignment_statement(
        &mut self,
        assign: &AssignmentExpression<'_>,
        body: &mut Body,
        block: BlockId,
    ) -> Result<bool, SmeltError> {
        if assign.operator != AssignmentOperator::Assign
            || !Self::is_assignment_pattern(&assign.left)
        {
            return Ok(false);
        }
        let value = self.expression(&assign.right, body)?;
        self.store_into_target(&assign.left, value, body, block)?;
        Ok(true)
    }

    /// Lower `pattern = value` as an expression: it evaluates to the whole
    /// `value`, after the stores.
    pub(in crate::lowering) fn pattern_assignment_expression(
        &mut self,
        assign: &AssignmentExpression<'_>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let span = self.span(assign.span.start, assign.span.end);
        let block = body.push_block(span);
        let kept = self.with_stmt_block(block, |this| {
            let value = this.expression(&assign.right, body)?;
            let local = this.keep_pattern_source(value, body, block);
            let source = Self::local_read(local, Self::body_expr_span(body, value), body);
            this.store_into_target(&assign.left, source, body, block)?;
            Ok::<_, SmeltError>(Self::local_read(local, span, body))
        })?;
        if let Some(entry) = body.block_at_mut(block) {
            entry.tail = Some(kept);
        }
        let ty = Self::expr_ty(body, kept);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        }))
    }

    /// Store `value` into `target`, a place or a pattern, at the end of `block`.
    pub(in crate::lowering) fn store_into_target(
        &mut self,
        target: &AssignmentTarget<'_>,
        value: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        self.with_stmt_block(block, |this| {
            this.store_pattern_part(PatternTarget::Written(target), None, value, body, block)
        })
    }

    /// Store `value`, one part of a destructured value, into `target`, or the
    /// target's default where it is `undefined`.
    fn store_pattern_part(
        &mut self,
        target: PatternTarget<'_, '_>,
        default: TargetDefault<'_, '_>,
        value: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        if let PatternTarget::Written(
            pattern @ (AssignmentTarget::ArrayAssignmentTarget(_)
            | AssignmentTarget::ObjectAssignmentTarget(_)),
        ) = target
        {
            let hint = Self::expr_ty(body, value);
            let value = self.defaulted_part(target, default, hint, value, body, block)?;
            return match pattern {
                AssignmentTarget::ArrayAssignmentTarget(array) => {
                    self.store_array_pattern(array, value, body, block)
                }
                AssignmentTarget::ObjectAssignmentTarget(object) => {
                    self.store_object_pattern(object, value, body, block)
                }
                _ => Ok(()),
            };
        }
        let global = match target {
            PatternTarget::Written(written) => self.assignment_target_mutable_global(written),
            PatternTarget::Name(name) => self.mutable_global_name(name.name.as_str()),
        };
        let place = match target {
            PatternTarget::Written(written) => self.assignment_target_expr(written, body)?,
            PatternTarget::Name(name) => self.identifier_expression(
                name.name.as_str(),
                name.span.start,
                name.span.end,
                body,
            )?,
        };
        let place_ty = match body.expr_at(place).map(|expr| &expr.kind) {
            Some(ExprKind::Local(local)) => Self::local_ty(body, *local),
            _ => Self::expr_ty(body, place),
        };
        let value = if default.is_some() {
            self.defaulted_part(target, default, place_ty, value, body, block)?
        } else {
            self.part_at_place(value, place_ty, body);
            value
        };
        let stored_ty = Self::expr_ty(body, value);
        let store = match global {
            Some(global) => {
                let span = Self::body_expr_span(body, place);
                Stmt::Expr(self.static_target_store(global, value, stored_ty, span, body)?)
            }
            None => self.store_statement(place, value, body),
        };
        body.push_stmt_to_block(block, store);
        let name = match target {
            PatternTarget::Written(AssignmentTarget::AssignmentTargetIdentifier(name)) => name,
            PatternTarget::Name(name) => name,
            PatternTarget::Written(_) => return Ok(()),
        };
        self.observe_assigned_type(name.name.as_str(), stored_ty, body);
        Ok(())
    }

    /// Read `value`, an element past whose list's end is `undefined`, as the
    /// element itself where the place it goes to has no room for `undefined`.
    fn part_at_place(&self, value: ExprId, place_ty: smelt_hir::TypeId, body: &mut Body) {
        let types = &self.ctx.krate.types;
        let Some(&Type::Optional(item_ty, _)) = types.get(Self::expr_ty(body, value)) else {
            return;
        };
        let room = matches!(types.get(place_ty), Some(Type::Optional(..)))
            && !matches!(types.get(item_ty), Some(Type::Optional(..)));
        if !room
            && let Some(expr) = body.expr_at_mut(value)
            && matches!(expr.kind, ExprKind::Index { .. })
        {
            expr.ty = item_ty;
        }
    }

    /// `value`, or the default `target` has for it; `hint` is the type the
    /// default is written for.
    fn defaulted_part(
        &mut self,
        target: PatternTarget<'_, '_>,
        default: TargetDefault<'_, '_>,
        hint: smelt_hir::TypeId,
        value: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<ExprId, SmeltError> {
        let Some((written, span)) = default else {
            return Ok(value);
        };
        let concrete = match target {
            PatternTarget::Written(
                AssignmentTarget::ArrayAssignmentTarget(_)
                | AssignmentTarget::ObjectAssignmentTarget(_),
            ) => self.checker_types_concretely(target.span()),
            _ => self.ctx.krate.types.get(hint) != Some(&Type::Unknown),
        };
        let default = PatternDefault {
            value: written,
            hint: self.non_nullish_type(hint).or(Some(hint)),
            concrete,
            span: self.span(span.start, span.end),
        };
        self.pattern_default(Some(value), &default, body, block)
    }

    /// Store the elements of `value` into the targets of `array`.
    fn store_array_pattern(
        &mut self,
        array: &ArrayAssignmentTarget<'_>,
        value: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        let value = self.present_value(value, &ObjectUse::Iterate, body);
        let count = array.rest.is_none().then_some(array.elements.len());
        let span = Self::body_expr_span(body, value);
        let mut source = self.array_pattern_source(value, count, span, body, block)?;
        // JavaScript evaluates the value before it writes any target: a swap
        // (`[xs[i], xs[j]] = [xs[j], xs[i]]`) must not observe its own writes.
        let local = self.keep_pattern_source(source.receiver, body, block);
        source.receiver = Self::local_read(local, span, body);
        for (index, element) in array.elements.iter().enumerate() {
            let Some(element) = element else {
                continue;
            };
            let part_span = self.span(element.span().start, element.span().end);
            let part = self.array_pattern_item(&source, index, part_span, body)?;
            self.store_maybe_default(element, part, body, block)?;
        }
        if let Some(rest) = &array.rest {
            let rest_span = self.span(rest.span.start, rest.span.end);
            let taken = self.array_pattern_rest(&source, array.elements.len(), rest_span, body)?;
            let target = PatternTarget::Written(&rest.target);
            self.store_pattern_part(target, None, taken, body, block)?;
        }
        Ok(())
    }

    /// Store the properties of `value` into the targets of `object`.
    fn store_object_pattern(
        &mut self,
        object: &ObjectAssignmentTarget<'_>,
        value: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        let value = self.present_value(value, &ObjectUse::Destructure, body);
        self.locate_pattern_source(value, self.span(object.span.start, object.span.end), body);
        let span = Self::body_expr_span(body, value);
        let local = self.keep_pattern_source(value, body, block);
        let receiver = Self::local_read(local, span, body);
        let mut omitted_keys = Vec::new();
        for property in &object.properties {
            let property_span = self.span(property.span().start, property.span().end);
            match property {
                AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(shorthand) => {
                    let key = PatternKey::Name(shorthand.binding.name.as_str());
                    let (part, omitted) =
                        self.object_pattern_property(receiver, key, property_span, body)?;
                    omitted_keys.push(omitted);
                    let default = shorthand.init.as_ref().map(|init| (init, shorthand.span));
                    let target = PatternTarget::Name(&shorthand.binding);
                    self.store_pattern_part(target, default, part, body, block)?;
                }
                AssignmentTargetProperty::AssignmentTargetPropertyProperty(keyed) => {
                    let key = PatternKey::Property {
                        key: &keyed.name,
                        computed: keyed.computed,
                    };
                    let (part, omitted) =
                        self.object_pattern_property(receiver, key, property_span, body)?;
                    omitted_keys.push(omitted);
                    self.store_maybe_default(&keyed.binding, part, body, block)?;
                }
            }
        }
        if let Some(rest) = &object.rest {
            let taken = self.object_pattern_rest(receiver, &omitted_keys, body, block);
            let target = PatternTarget::Written(&rest.target);
            self.store_pattern_part(target, None, taken, body, block)?;
        }
        Ok(())
    }

    /// Store `part` into `target`, which may carry a default.
    fn store_maybe_default(
        &mut self,
        target: &AssignmentTargetMaybeDefault<'_>,
        part: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        let (target, default) = match target {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(defaulted) => {
                (&defaulted.binding, Some((&defaulted.init, defaulted.span)))
            }
            _ => (target.to_assignment_target(), None),
        };
        self.store_pattern_part(PatternTarget::Written(target), default, part, body, block)
    }

    /// A new local holding `value`, declared at the end of `block`.
    fn keep_pattern_source(&mut self, value: ExprId, body: &mut Body, block: BlockId) -> LocalId {
        let ty = Self::expr_ty(body, value);
        let span = Self::body_expr_span(body, value);
        let name = self.intern_synthesized_name("__smelt_destructure");
        let local = body.push_local(LocalDecl {
            name: Some(name),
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
        local
    }

    /// A read of `local` at `span`.
    fn local_read(local: LocalId, span: Span, body: &mut Body) -> ExprId {
        let ty = Self::local_ty(body, local);
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }
}
