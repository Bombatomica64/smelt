//! Destructuring patterns: `let { a, b: [c] } = value` and parameter patterns,
//! lowered to one local declaration per bound name, and assignments
//! (`[xs[i], xs[j]] = [xs[j], xs[i]]`), lowered to one store per place.

use crate::SmeltError;
use crate::context::ObjectUse;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::js_text::{has_lone_surrogate, js_str_literal};
use crate::lowering::stmt::destructured_pattern::{DestructuringPattern, PatternShape};
use oxc::ast::ast::{BindingPattern, Expression, PropertyKey};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, FileId, Literal, LocalDecl, Pattern, Span, Stmt, Type,
};

/// The default of a pattern element: `d` of `{ a = d }`.
struct PatternDefault<'e, 'a> {
    /// Where the element's target is written.
    target: oxc::span::Span,
    /// The default.
    right: &'e Expression<'a>,
    /// The whole element.
    span: oxc::span::Span,
}

impl ModuleBuilder<'_> {
    /// Lower a binding pattern in a variable declaration.
    pub(in crate::lowering) fn binding_declaration(
        &mut self,
        pattern: &BindingPattern<'_>,
        value: Option<smelt_hir::ExprId>,
        annotated_ty: Option<smelt_hir::TypeId>,
        mutable: bool,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        self.destructure(
            DestructuringPattern::Declared(pattern),
            value,
            annotated_ty,
            mutable,
            body,
            block,
        )
    }

    /// Take `value` apart by `pattern`: declare each name, or write each place,
    /// in source order.
    pub(in crate::lowering) fn destructure(
        &mut self,
        pattern: DestructuringPattern<'_, '_>,
        value: Option<smelt_hir::ExprId>,
        annotated_ty: Option<smelt_hir::TypeId>,
        mutable: bool,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let shape = pattern.shape();
        let span = pattern.span();
        // Destructuring a missing record entry throws, as any other use of it as
        // an object does.
        let value = match shape {
            PatternShape::Object { .. } => {
                value.map(|value| self.present_value(value, &ObjectUse::Destructure, body))
            }
            PatternShape::Array { .. } => {
                value.map(|value| self.present_value(value, &ObjectUse::Iterate, body))
            }
            PatternShape::Name(_) | PatternShape::Place(_) | PatternShape::Default { .. } => value,
        };
        // The places a pattern writes can be what its value is read through
        // (`({ next: node, value } = node)`), so the value is held first.
        let value = match (pattern, value) {
            (DestructuringPattern::Assigned(_), Some(value))
                if matches!(shape, PatternShape::Object { .. }) =>
            {
                Some(self.held_value(value, self.span(span.start, span.end), body, block))
            }
            (_, value) => value,
        };
        match shape {
            PatternShape::Place(place) => {
                let Some(value) = value else {
                    return Ok(());
                };
                self.store_destructured(place, value, body, block)
            }
            PatternShape::Name(binding) => {
                // An erased binding (no type, or an erased derived type from a
                // pattern element) takes the checker's type for it. A source
                // `any` annotation stays erased: the checker answers `any`,
                // which is never adopted.
                let erased_annotation = annotated_ty
                    .is_none_or(|annotated| self.type_is_erased_binding_type(annotated));
                let typed_value = if erased_annotation {
                    value.map(|value| self.checker_typed_erased_binding(binding, value, body))
                } else {
                    value
                };
                let annotated_ty = match (annotated_ty, typed_value) {
                    (Some(annotated), Some(typed)) if typed_value != value => {
                        let typed_ty = Self::expr_ty(body, typed);
                        if typed_ty == annotated {
                            Some(annotated)
                        } else {
                            Some(typed_ty)
                        }
                    }
                    (annotated, _) => annotated,
                };
                let ty = annotated_ty
                    .or_else(|| typed_value.map(|expr_id| Self::expr_ty(body, expr_id)))
                    .unwrap_or_else(|| {
                        self.erase_with(ErasureReason::MissingAnnotation, binding.name.as_str())
                    });
                // `const x: never = value` is an exhaustiveness check: TypeScript
                // accepted it only because it proved `value` has no possible
                // type left, so control never reaches it. The initializer is
                // evaluated (it may itself diverge, `fail()`), then the binding
                // diverges, as Rust's `unreachable!()` would; `x` is declared
                // without a value, and every read of it is dead code.
                //
                // A literal initializer is a value of its own literal type, never
                // of `never`, so that source is invalid and stays refused.
                if annotated_ty.is_some()
                    && matches!(self.ctx.krate.types.get(ty), Some(Type::Never))
                    && typed_value.is_some_and(|initializer| {
                        matches!(
                            body.expr_at(initializer).map(|expr| &expr.kind),
                            Some(ExprKind::Literal(_))
                        )
                    })
                {
                    return Err(SmeltError::unsupported(
                        self.span(binding.span.start, binding.span.end),
                        "a literal initializer is never a value of type `never`",
                    ));
                }
                let typed_value = if annotated_ty.is_some()
                    && matches!(self.ctx.krate.types.get(ty), Some(Type::Never))
                    && let Some(initializer) = typed_value
                {
                    body.push_stmt_to_block(block, Stmt::Expr(initializer));
                    let string_ty = self.ctx.krate.types.intern(Type::String);
                    let message = body.push_expr(Expr {
                        kind: ExprKind::Literal(Literal::String(format!(
                            "unreachable: the `never` binding `{}` was reached",
                            binding.name.as_str()
                        ))),
                        ty: string_ty,
                        span: self.span(binding.span.start, binding.span.end),
                    });
                    body.push_stmt_to_block(block, Stmt::Throw(message));
                    None
                } else {
                    typed_value
                };
                let name = binding.name.as_str();
                let symbol = self.intern_source_name(name);
                let local = body.push_local(LocalDecl {
                    name: Some(symbol),
                    ty,
                    mutable,
                    span: self.span(binding.span.start, binding.span.end),
                });
                if let Some(initializer) = typed_value {
                    let declaration = self.span(binding.span.start, binding.span.end);
                    self.record_absent_local(declaration, initializer, body);
                }
                if typed_value
                    .is_some_and(|expr_id| self.expression_is_known_date_value(expr_id, body))
                    || self.type_is_known_date_value(ty)
                {
                    self.scope.mark_date_value(local);
                }
                // An explicit `any` annotation pins the local to the erased
                // `Unknown` boundary: record it so later concrete assignments do
                // not flow-narrow its storage type away from `Unknown`.
                if annotated_ty.is_some_and(|annotated| {
                    matches!(self.ctx.krate.types.get(annotated), Some(Type::Unknown))
                }) {
                    self.scope.mark_explicit_any(local);
                }
                self.scope.bind(name.to_owned(), local);
                let pat = body.push_pattern(Pattern::Binding(local));
                body.push_stmt_to_block(
                    block,
                    Stmt::Let {
                        pat,
                        ty,
                        value: typed_value,
                    },
                );
                Ok(())
            }
            PatternShape::Object { properties, rest } => {
                let Some(receiver) = value else {
                    return Err(SmeltError::unsupported(
                        self.span(span.start, span.end),
                        "object destructuring requires an initializer",
                    ));
                };
                // A nested pattern has no source expression for its value: the
                // checker types the pattern itself.
                let pattern_span = self.span(span.start, span.end);
                let value_span = Self::body_expr_span(body, receiver);
                let untyped = self.ts_facts.is_some_and(|facts| {
                    facts
                        .type_id_at(&self.path, value_span.start, value_span.end)
                        .is_none()
                });
                if untyped && let Some(expr) = body.expr_at_mut(receiver) {
                    expr.span = pattern_span;
                }
                let mut omitted_keys = Vec::new();
                for property in &properties {
                    let (extracted, omitted_key) = self.pattern_property(
                        receiver,
                        property.key,
                        property.computed,
                        property.span,
                        body,
                    )?;
                    let ty = Self::expr_ty(body, extracted);
                    self.note_pattern_item(property.value.shape(), extracted, body);
                    omitted_keys.push(omitted_key);
                    self.destructure(
                        property.value,
                        Some(extracted),
                        Some(ty),
                        mutable,
                        body,
                        block,
                    )?;
                }
                if let Some(rest) = &rest {
                    self.object_rest_binding_declaration(
                        rest.argument,
                        receiver,
                        &omitted_keys,
                        body,
                        block,
                    )?;
                }
                Ok(())
            }
            PatternShape::Array { elements, rest } => {
                let Some(initial_receiver) = value else {
                    return Err(SmeltError::unsupported(
                        self.span(span.start, span.end),
                        "array destructuring requires an initializer",
                    ));
                };
                let count = rest.is_none().then_some(elements.len());
                let mut receiver =
                    self.pattern_items(initial_receiver, count, span, body, block)?;
                if matches!(pattern, DestructuringPattern::Assigned(_)) {
                    receiver =
                        self.held_value(receiver, self.span(span.start, span.end), body, block);
                }
                for (index, element) in elements.iter().copied().enumerate() {
                    let Some(element) = element else {
                        continue;
                    };
                    // A place has a declared type: the item is stored as
                    // `place = items[index]` stores it.
                    let may_miss = !matches!(element.shape(), PatternShape::Place(_))
                        || self.checker_types_as_tuple(span);
                    let extracted =
                        self.pattern_item(receiver, index, element.span(), may_miss, body)?;
                    // A tuple stored as a list types all its positions as one.
                    let stored_as_tuple = matches!(
                        self.ctx.krate.types.get(Self::expr_ty(body, receiver)),
                        Some(Type::Tuple(_))
                    );
                    let extracted = if stored_as_tuple {
                        extracted
                    } else {
                        self.checker_tuple_pattern_element(
                            span,
                            index,
                            matches!(element.shape(), PatternShape::Default { .. }),
                            element.span().end,
                            extracted,
                            body,
                        )
                    };
                    let item_ty = Self::expr_ty(body, extracted);
                    self.note_pattern_item(element.shape(), extracted, body);
                    self.destructure(
                        element,
                        Some(extracted),
                        Some(item_ty),
                        mutable,
                        body,
                        block,
                    )?;
                }
                if let Some(rest) = &rest {
                    let extracted =
                        self.pattern_rest_items(receiver, elements.len(), rest.span, body)?;
                    let extracted =
                        self.checker_tuple_pattern_rest(span, elements.len(), extracted, body);
                    let rest_ty = Self::expr_ty(body, extracted);
                    self.destructure(
                        rest.argument,
                        Some(extracted),
                        Some(rest_ty),
                        mutable,
                        body,
                        block,
                    )?;
                }
                Ok(())
            }
            PatternShape::Default { left, right } => {
                let default = PatternDefault {
                    target: left.span(),
                    right,
                    span,
                };
                let value = self.value_or_default(value, &default, annotated_ty, body, block)?;
                let ty = Self::expr_ty(body, value);
                self.destructure(left, Some(value), Some(ty), mutable, body, block)
            }
        }
    }

    /// Remember that the name `shape` declares takes `item`, where that is an
    /// item of a list that nothing asserts to be there.
    fn note_pattern_item(
        &mut self,
        shape: PatternShape<'_, '_>,
        item: smelt_hir::ExprId,
        body: &Body,
    ) {
        let (PatternShape::Name(binding), Some(ExprKind::Index { receiver, .. })) =
            (shape, body.expr_at(item).map(|expr| &expr.kind))
        else {
            return;
        };
        let holder = self.ctx.krate.types.get(Self::expr_ty(body, *receiver));
        if matches!(holder, Some(Type::List(_))) {
            let declaration = self.span(binding.span.start, binding.span.end);
            self.note_item_local(declaration);
        }
    }

    /// The property `key` a pattern reads from `receiver`, and the key a rest
    /// element leaves out for it.
    fn pattern_property(
        &mut self,
        receiver: smelt_hir::ExprId,
        key: &PropertyKey<'_>,
        computed: bool,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let read_span = self.span(span.start, span.end);
        let receiver_ty = Self::expr_ty(body, receiver);
        // A key holding a lone surrogate has no field spelling, so it reads by
        // its exact runtime key, as a computed key does.
        // A number names an item, except where the type declares such a member.
        let names_item = matches!(key, PropertyKey::NumericLiteral(_))
            && !matches!(
                self.ctx.krate.types.get(receiver_ty),
                Some(Type::Class { .. })
            );
        if computed
            || names_item
            || matches!(key, PropertyKey::StringLiteral(literal) if has_lone_surrogate(literal.value))
        {
            let index = self.property_key_index_expression(key, body)?;
            if let Some(item) = self.tuple_item(receiver, index, read_span, body) {
                return Ok((item, index));
            }
            let ty = self.computed_item_type(receiver_ty, Self::expr_ty(body, index))?;
            let read = body.push_expr(Expr {
                kind: ExprKind::Index { receiver, index },
                ty,
                span: read_span,
            });
            return Ok((self.record_lookup(read, body), index));
        }
        let field = self.property_key_symbol(key)?;
        let omitted_key = self.object_destructuring_static_key_expr(key, body)?;
        let read = self.pattern_field(receiver, field, read_span, body)?;
        Ok((read, omitted_key))
    }

    /// The item of the tuple `receiver` that the number `index` names, where the
    /// tuple has one there.
    fn tuple_item(
        &self,
        receiver: smelt_hir::ExprId,
        index: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(Self::expr_ty(body, receiver))
        else {
            return None;
        };
        let ExprKind::Literal(Literal::Float(position)) = body.expr_at(index)?.kind else {
            return None;
        };
        let (at, ty) = items
            .iter()
            .enumerate()
            .find(|(at, _)| Self::numeric_property_key_name(position) == at.to_string())?;
        Some(body.push_expr(Expr {
            kind: ExprKind::TupleIndex {
                tuple: receiver,
                index: at,
            },
            ty: *ty,
            span,
        }))
    }

    /// The type of what a pattern reads from a value of type `receiver` by a
    /// computed key of type `key`: an item of a list, which may not be there,
    /// where the key is a number.
    fn computed_item_type(
        &mut self,
        receiver: smelt_hir::TypeId,
        key: smelt_hir::TypeId,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let types = &self.ctx.krate.types;
        let is_position = matches!(types.get(receiver), Some(Type::List(_)))
            && matches!(types.get(key), Some(Type::Float | Type::Int));
        if !is_position {
            return Ok(self.dynamic_field_type(receiver));
        }
        let item = self.index_type(receiver)?;
        Ok(smelt_hir::type_normalize::admit_undefined(
            &mut self.ctx.krate.types,
            item,
        ))
    }

    /// The member `field` a pattern reads from `receiver`.
    fn pattern_field(
        &mut self,
        receiver: smelt_hir::ExprId,
        field: smelt_hir::Symbol,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let receiver_ty = Self::expr_ty(body, receiver);
        let field_name = self
            .ctx
            .krate
            .symbols
            .get(field)
            .unwrap_or_default()
            .to_owned();
        if let Some(extracted) =
            self.iterator_result_member(receiver, receiver_ty, &field_name, span, body)
        {
            return Ok(extracted);
        }
        if self.element_count_member(receiver_ty, &field_name) {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Len { operand: receiver },
                ty: self.ctx.krate.types.intern(Type::Float),
                span,
            }));
        }
        let ty = self.class_field_type(receiver_ty, field)?;
        let read = body.push_expr(Expr {
            kind: ExprKind::Field { receiver, field },
            ty,
            span,
        });
        Ok(self.record_lookup(read, body))
    }

    /// The list or tuple an array pattern written at `span` reads `value`'s
    /// items from: the first `count`, or all of them for a rest element.
    fn pattern_items(
        &mut self,
        value: smelt_hir::ExprId,
        count: Option<usize>,
        span: oxc::span::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let pattern_span = self.span(span.start, span.end);
        // An iterable that is not a list (a generator, an object with
        // `[Symbol.iterator]()`) gives the elements the pattern binds.
        let iterated = self.destructured_iterable(value, count, pattern_span, body)?;
        let iterated = self.collection_items(iterated, pattern_span, body);
        let source = self.erased_destructuring_source(iterated, count, body, block, pattern_span);
        let source_ty = Self::expr_ty(body, source);
        let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(source_ty) else {
            return Ok(source);
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: source },
            ty: present,
            span: pattern_span,
        }))
    }

    /// The items of `value` as a list when it is a `Set` or a `Map`, which have
    /// no index of their own.
    fn collection_items(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let (kind, item_ty) = match self.ctx.krate.types.get(Self::expr_ty(body, value)) {
            Some(&Type::Set(item)) => {
                let op = smelt_hir::SetProjectionOp::Values;
                (ExprKind::SetProjection { op, set: value }, item)
            }
            Some(&Type::JsMap(key, held)) => {
                let op = smelt_hir::DictProjectionOp::Entries;
                let entry = self.ctx.krate.types.intern(Type::Tuple(vec![key, held]));
                (ExprKind::DictProjection { op, dict: value }, entry)
            }
            _ => return value,
        };
        let ty = self.ctx.krate.types.intern(Type::List(item_ty));
        body.push_expr(Expr { kind, ty, span })
    }

    /// Item `position` of `receiver`, a list or a tuple, for the pattern element
    /// at `span`. `may_miss` types a list's as absent past its end.
    fn pattern_item(
        &mut self,
        receiver: smelt_hir::ExprId,
        position: usize,
        span: oxc::span::Span,
        may_miss: bool,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let receiver_ty = Self::expr_ty(body, receiver);
        let item_span = self.span(span.start, span.end);
        if let Some(Type::Tuple(items)) = self.ctx.krate.types.get(receiver_ty) {
            let Some(&ty) = items.get(position) else {
                return Err(SmeltError::unsupported(
                    item_span,
                    "array destructuring index is outside tuple type",
                ));
            };
            return Ok(body.push_expr(Expr {
                kind: ExprKind::TupleIndex {
                    tuple: receiver,
                    index: position,
                },
                ty,
                span: item_span,
            }));
        }
        let ty = match self.item_of_tuple_arms(receiver_ty, position) {
            Some(ty) => ty,
            None if may_miss => {
                let item = self.index_type(receiver_ty)?;
                let absence = smelt_hir::Absence::Undefined;
                self.ctx.krate.types.intern(Type::Optional(item, absence))
            }
            None => self.index_type(receiver_ty)?,
        };
        let index = self.pattern_position(position, span, body)?;
        Ok(body.push_expr(Expr {
            kind: ExprKind::Index { receiver, index },
            ty,
            span: item_span,
        }))
    }

    /// The number `position` of a pattern element.
    fn pattern_position(
        &mut self,
        position: usize,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let element_span = self.span(span.start, span.end);
        let index = u32::try_from(position).map_err(|err| {
            SmeltError::unsupported(
                element_span,
                format!("array destructuring index is too large: {err}"),
            )
        })?;
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(f64::from(index))),
            ty,
            span: element_span,
        }))
    }

    /// The items of `receiver` from `start` on, as a new list: what the rest
    /// element at `span` takes.
    fn pattern_rest_items(
        &mut self,
        receiver: smelt_hir::ExprId,
        start: usize,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let receiver_ty = Self::expr_ty(body, receiver);
        let rest_span = self.span(span.start, span.end);
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(receiver_ty).cloned() else {
            let item_ty = self.index_type(receiver_ty)?;
            let ty = self.ctx.krate.types.intern(Type::List(item_ty));
            let first = self.pattern_position(start, span, body)?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ListSlice {
                    list: receiver,
                    start: Some(first),
                    end: None,
                },
                ty,
                span: rest_span,
            }));
        };
        let mut unique: Vec<smelt_hir::TypeId> = Vec::new();
        for item in items.iter().skip(start) {
            if !unique.contains(item) {
                unique.push(*item);
            }
        }
        let item_ty = match unique.as_slice() {
            [] => self.erase_with(ErasureReason::MissingAnnotation, "empty tuple rest"),
            [single] => *single,
            _ => self.ctx.krate.types.intern(Type::Union(unique)),
        };
        let ty = self.ctx.krate.types.intern(Type::List(item_ty));
        let taken = items
            .iter()
            .enumerate()
            .skip(start)
            .map(|(index, item)| {
                body.push_expr(Expr {
                    kind: ExprKind::TupleIndex {
                        tuple: receiver,
                        index,
                    },
                    ty: *item,
                    span: rest_span,
                })
            })
            .collect();
        Ok(body.push_expr(Expr {
            kind: ExprKind::ListLit(taken),
            ty,
            span: rest_span,
        }))
    }

    /// The value a pattern element with a default takes: `value`, or the
    /// default where `value` is `undefined`. A `null` is a value.
    fn value_or_default(
        &mut self,
        value: Option<smelt_hir::ExprId>,
        default: &PatternDefault<'_, '_>,
        annotated_ty: Option<smelt_hir::TypeId>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let fallback_hint = annotated_ty
            .and_then(|ty| self.non_nullish_type(ty))
            .or(annotated_ty);
        let fallback = self.expression_with_hint(default.right, body, fallback_hint)?;
        let Some(value) = value else {
            return Ok(fallback);
        };
        let fallback_ty = Self::expr_ty(body, fallback);
        let value_ty = Self::expr_ty(body, value);
        let span = self.span(default.span.start, default.span.end);
        let erased_upstream = self.checker_types_binding_concretely(default.target);
        match self.ctx.krate.types.get(value_ty) {
            Some(Type::None(smelt_hir::Absence::Undefined)) => return Ok(fallback),
            // Never `undefined`, so the default never applies.
            Some(
                Type::None(smelt_hir::Absence::Null) | Type::Optional(_, smelt_hir::Absence::Null),
            ) => {
                return Ok(value);
            }
            // `const { x = true } = rec` with `rec: Record<string, unknown>`
            // binds `x: unknown`, as TypeScript types it: a present value of
            // ANY type wins over the default. Typing the binding from the
            // default asserted `"t"` to `true`. The binding stays at the
            // source's own `unknown` (the declared dynamic boundary), and the
            // default joins it.
            Some(Type::Unknown) if !erased_upstream => {
                let fallback = Self::fallback_at_type(fallback, fallback_ty, value_ty, body);
                return Ok(
                    self.default_when_undefined(value, fallback, value_ty, span, body, block)
                );
            }
            // The checker types the binding concretely: the value was erased
            // upstream (an unmodeled declaration), and the default's type is
            // the recovered one.
            Some(Type::Unknown) => {
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::OptionalCoalesce {
                        optional: value,
                        fallback,
                    },
                    ty: fallback_ty,
                    span,
                }));
            }
            // A `T` may be a type that has `undefined`.
            Some(Type::TypeParam { .. }) if fallback_ty == value_ty => {
                return Ok(
                    self.default_when_undefined(value, fallback, value_ty, span, body, block)
                );
            }
            _ => {}
        }
        let present_ty = match self.ctx.krate.types.get(value_ty) {
            Some(&Type::Optional(present_ty, _)) => present_ty,
            _ => value_ty,
        };
        if self.ctx.krate.types.get(present_ty) == Some(&Type::Unknown) {
            return Ok(self.erased_value_or_default(
                (value, present_ty),
                (fallback, fallback_ty),
                erased_upstream.then_some(default.target),
                span,
                body,
                block,
            ));
        }
        Ok(self.present_or_default((value, present_ty), (fallback, fallback_ty), span, body))
    }

    /// [`Self::value_or_default`] of an optional erased value, `unknown |
    /// undefined`; `recovered` is the target the checker types concretely.
    fn erased_value_or_default(
        &mut self,
        (value, present_ty): (smelt_hir::ExprId, smelt_hir::TypeId),
        (fallback, fallback_ty): (smelt_hir::ExprId, smelt_hir::TypeId),
        recovered: Option<oxc::span::Span>,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::ExprId {
        if let Some(target) = recovered {
            let optional = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty: smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, fallback_ty),
                span: self.span(target.start, target.end),
            });
            return body.push_expr(Expr {
                kind: ExprKind::OptionalCoalesce { optional, fallback },
                ty: fallback_ty,
                span,
            });
        }
        // The binding is `unknown`, not the default's type.
        let fallback = Self::fallback_at_type(fallback, fallback_ty, present_ty, body);
        // An absent `Option` is `undefined`; a present one still holds a
        // tagged value that may be `undefined`.
        let undefined = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Undefined),
            ty: present_ty,
            span,
        });
        let present = body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce {
                optional: value,
                fallback: undefined,
            },
            ty: present_ty,
            span,
        });
        self.default_when_undefined(present, fallback, present_ty, span, body, block)
    }

    /// [`Self::value_or_default`] of a typed `T | undefined`.
    ///
    /// The default's type either already fits `present_ty` (equal, numerically
    /// compatible, or a member of a union that can inject it) or it does not.
    /// In the latter case the JavaScript binding is the *union* of the two:
    /// `const [s, n = 0] = str.split('e')` types `n` as `string | number`, the
    /// string element defaulting to the numeric `0`. Asserting a numeric
    /// default to a `String` element would leave a runtime `f64` statically
    /// typed as `String`; the coercion seam injects each arm instead.
    fn present_or_default(
        &mut self,
        (value, present_ty): (smelt_hir::ExprId, smelt_hir::TypeId),
        (fallback, fallback_ty): (smelt_hir::ExprId, smelt_hir::TypeId),
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let (base, _, admits_null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, present_ty);
        let fits = fallback_ty == present_ty
            || fallback_ty == base
            || self.numeric_type_compatible(base, fallback_ty);
        let holds_any = matches!(
            self.ctx.krate.types.get(base),
            Some(Type::Union(_) | Type::Unknown)
        );
        let fallback_span = Self::body_expr_span(body, fallback);
        let (fallback, ty) = if fits {
            (fallback, present_ty)
        } else if holds_any {
            let asserted = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: fallback },
                ty: present_ty,
                span: fallback_span,
            });
            (asserted, present_ty)
        } else {
            let unified = self
                .ctx
                .krate
                .types
                .intern(Type::Union(vec![present_ty, fallback_ty]));
            (fallback, unified)
        };
        // `??` would replace a `null` too: one the type names, or one a type
        // parameter or an erased value may hold.
        let keeps_null = present_ty != Self::expr_ty(body, value)
            && (admits_null
                || self.holds_undefined(base)
                || matches!(self.ctx.krate.types.get(base), Some(Type::TypeParam { .. })));
        let kind = if keeps_null {
            ExprKind::OptionalDefault {
                optional: value,
                fallback,
            }
        } else {
            ExprKind::OptionalCoalesce {
                optional: value,
                fallback,
            }
        };
        let chosen = body.push_expr(Expr { kind, ty, span });
        if !keeps_null {
            let question = smelt_hir::ValueQuestion::OrDefault(fallback);
            body.note_typed_answer(chosen, smelt_hir::TypedAnswer::new(value, question));
        }
        chosen
    }

    /// Whether the TS7 checker gives the binding at `span` a type other than
    /// `unknown`/`any`. A binding whose value Smelt sees as erased but the
    /// checker types concretely was erased upstream, not declared dynamic.
    /// `false` without facts, where the declared `unknown` is taken at its word.
    fn checker_types_binding_concretely(&self, span: oxc::span::Span) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        facts
            .type_at(&self.path, span.start, span.end)
            .is_some_and(|ty| {
                !matches!(
                    ty.kind,
                    smelt_ts_model::TsTypeKind::Unknown | smelt_ts_model::TsTypeKind::Any
                )
            })
    }

    /// `value === undefined ? fallback : value` for a tagged `unknown` value, or
    /// one of a type parameter: a destructuring default applies to `undefined`
    /// only, so a present `null` (or `0`, `""`) is kept, and the default is
    /// evaluated only when it applies. `value` is read once, through a
    /// temporary.
    fn default_when_undefined(
        &mut self,
        value: smelt_hir::ExprId,
        fallback: smelt_hir::ExprId,
        value_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::ExprId {
        let temp = body.push_local(LocalDecl {
            name: None,
            ty: value_ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(temp));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty: value_ty,
                value: Some(value),
            },
        );
        let read = |arena: &mut Body| {
            arena.push_expr(Expr {
                kind: ExprKind::Local(temp),
                ty: value_ty,
                span,
            })
        };
        let tested = read(body);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let test = if self.ctx.krate.types.get(value_ty) == Some(&Type::Unknown) {
            ExprKind::UnknownIs {
                value: tested,
                kind: smelt_hir::UnknownKind::Undefined,
            }
        } else {
            let undefined_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
            let undefined = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Undefined),
                ty: undefined_ty,
                span,
            });
            ExprKind::BinOp {
                op: smelt_hir::BinOp::JsStrictEq,
                lhs: tested,
                rhs: undefined,
            }
        };
        let cond_value = body.push_expr(Expr {
            kind: test,
            ty: bool_ty,
            span,
        });
        let kept = read(body);
        body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond: cond_value,
                then_expr: fallback,
                else_expr: kept,
            },
            ty: value_ty,
            span,
        })
    }

    /// `fallback` (of type `fallback_ty`) viewed at `target_ty`, the binding's
    /// type: unchanged when they agree, else asserted to it.
    fn fallback_at_type(
        fallback: smelt_hir::ExprId,
        fallback_ty: smelt_hir::TypeId,
        target_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if fallback_ty == target_ty {
            return fallback;
        }
        let span = Self::body_expr_span(body, fallback);
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: fallback },
            ty: target_ty,
            span,
        })
    }

    /// Whether a value of `ty` is erased at run time: the carrier, an optional
    /// of it, or a list or tuple of it.
    fn type_is_erased_container(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown) => true,
            Some(Type::Optional(inner, _) | Type::List(inner)) => {
                self.type_is_erased_container(*inner)
            }
            Some(Type::Tuple(items)) => items
                .iter()
                .all(|item| self.type_is_erased_container(*item)),
            _ => false,
        }
    }

    /// Whether `ty` is a shape the generated Rust represents as itself:
    /// primitives, containers and tuples of such, and classes or interfaces the
    /// program declares. A host class Smelt does not model (`AbortSignal`)
    /// renders erased anyway, so adopting it would only add a cast that is
    /// erased again.
    fn checker_type_is_represented(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Bool | Type::Int | Type::Float | Type::String | Type::BigInt) => true,
            Some(Type::Optional(inner, _) | Type::List(inner) | Type::Set(inner)) => {
                self.checker_type_is_represented(*inner)
            }
            Some(Type::Tuple(items)) => items
                .iter()
                .all(|item| self.checker_type_is_represented(*item)),
            Some(Type::Class { name, args }) => {
                (self.find_interface(*name).is_some() || self.class_by_symbol(*name).is_some())
                    && args
                        .iter()
                        .all(|arg| self.checker_type_is_represented(*arg))
            }
            _ => false,
        }
    }

    /// Whether a binding's type is the erased carrier or an optional of it.
    fn type_is_erased_binding_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown) => true,
            Some(Type::Optional(inner, _)) => {
                matches!(self.ctx.krate.types.get(*inner), Some(Type::Unknown))
            }
            _ => false,
        }
    }

    /// A binding whose value is erased (`unknown`, or an optional `unknown`
    /// element read out of an erased array) takes the type TypeScript gave the
    /// binding, projected out of the erased value.
    ///
    /// `([x, y]) => x + y` as a ts-pattern handler: the checker types the
    /// parameter as a tuple it cannot always re-spell here, but `x` and `y`
    /// are each `number`. Without this both were `Option<SmeltUnknown>` and
    /// `x + y` did not compile (E0369). A binding the checker types as
    /// `unknown`, `never` or nothing keeps the erased value, and so does a part
    /// read out of a TYPED value (`const { start } = interval` with `interval:
    /// Interval<D, D>`), whose erased HIR type the backend renders as its real
    /// type: only a part of an erased value is erased at run time.
    fn checker_typed_erased_binding(
        &mut self,
        binding: &oxc::ast::ast::BindingIdentifier<'_>,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value_ty = Self::expr_ty(body, value);
        // Only a PART read out of an erased container: a whole erased value
        // bound to a name (`const start = performance.now()`) keeps the name
        // erased, since typing it moves the erased value into a temporary and
        // re-erases the name wherever it flows back into an erased position.
        let Some(ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. }) =
            body.expr_at(value).map(|expr| &expr.kind)
        else {
            return value;
        };
        let receiver_ty = Self::expr_ty(body, *receiver);
        if !self.type_is_erased_container(receiver_ty) {
            return value;
        }
        let erased_inner = match self.ctx.krate.types.get(value_ty) {
            Some(Type::Unknown) => false,
            Some(Type::Optional(inner, _))
                if matches!(self.ctx.krate.types.get(*inner), Some(Type::Unknown)) =>
            {
                true
            }
            _ => return value,
        };
        let Some(checked) = self
            .checker_binding_type(binding.span.start, binding.span.end)
            .filter(|checked| self.checker_type_is_represented(*checked))
        else {
            return value;
        };
        let span = self.span(binding.span.start, binding.span.end);
        // A record read by a key nothing proves present may be `undefined`,
        // which the checker's type leaves out: the conversion keeps it
        // (`lowering::record_reads`).
        let checked = if self.record_read_may_miss(body, value) {
            smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, checked)
        } else {
            checked
        };
        let erased = if erased_inner {
            let unknown =
                self.unknown_type(crate::lowering::erasure::NotNewErasure::ErasedUpstream);
            let undefined = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty: unknown,
                span,
            });
            body.push_expr(Expr {
                kind: ExprKind::OptionalCoalesce {
                    optional: value,
                    fallback: undefined,
                },
                ty: unknown,
                span,
            })
        } else {
            value
        };
        body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: erased,
                target: checked,
            },
            ty: checked,
            span,
        })
    }

    /// Create a string key expression for a static object destructuring property.
    pub(in crate::lowering) fn object_destructuring_static_key_expr(
        &mut self,
        key: &PropertyKey<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let (text, start, end) = match key {
            PropertyKey::StaticIdentifier(identifier) => (
                identifier.name.as_str().to_owned(),
                identifier.span.start,
                identifier.span.end,
            ),
            PropertyKey::PrivateIdentifier(identifier) => (
                identifier.name.as_str().to_owned(),
                identifier.span.start,
                identifier.span.end,
            ),
            PropertyKey::StringLiteral(literal) => {
                let ty = self.ctx.krate.types.intern(Type::String);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(js_str_literal(literal.value)),
                    ty,
                    span: self.span(literal.span.start, literal.span.end),
                }));
            }
            PropertyKey::NumericLiteral(literal) => (
                Self::numeric_property_key_name(literal.value),
                literal.span.start,
                literal.span.end,
            ),
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(key.span().start, key.span().end),
                    "object destructuring rest keys must be static identifiers or string literals",
                ));
            }
        };
        let ty = self.ctx.krate.types.intern(Type::String);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(text)),
            ty,
            span: self.span(start, end),
        }))
    }

    /// Bind an object rest pattern by copying the receiver and deleting extracted keys.
    pub(in crate::lowering) fn object_rest_binding_declaration(
        &mut self,
        pattern: DestructuringPattern<'_, '_>,
        receiver: smelt_hir::ExprId,
        omitted_keys: &[smelt_hir::ExprId],
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let rest_value = self.pattern_rest_record(receiver, omitted_keys, body, block);
        let rest_ty = Self::expr_ty(body, rest_value);
        self.destructure(pattern, Some(rest_value), Some(rest_ty), false, body, block)
    }

    /// A copy of the object `receiver` without `omitted_keys`: what an object
    /// pattern's rest element takes.
    fn pattern_rest_record(
        &mut self,
        receiver: smelt_hir::ExprId,
        omitted_keys: &[smelt_hir::ExprId],
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::ExprId {
        let receiver = self.list_as_record(receiver, body).unwrap_or(receiver);
        let rest_ty = if let Some(Type::Dict(_, _)) =
            self.ctx.krate.types.get(Self::expr_ty(body, receiver))
        {
            Self::expr_ty(body, receiver)
        } else {
            let key_ty = self.ctx.krate.types.intern(Type::String);
            let receiver_ty = Self::expr_ty(body, receiver);
            let value_ty = self.callback_erase_unless_unknown(
                receiver_ty,
                ErasureReason::DynamicOperator,
                "object rest",
            );
            self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
        };
        let receiver_span = Self::body_expr_span(body, receiver);
        let rest_value = body.push_expr(Expr {
            kind: ExprKind::DictCopy { dict: receiver },
            ty: rest_ty,
            span: receiver_span,
        });
        for key in omitted_keys {
            let key_span = Self::body_expr_span(body, *key);
            let removed = body.push_expr(Expr {
                kind: ExprKind::DictRemoveKey {
                    dict: rest_value,
                    key: *key,
                },
                ty: self.ctx.krate.types.intern(Type::Bool),
                span: key_span,
            });
            body.push_stmt_to_block(block, Stmt::Expr(removed));
        }
        rest_value
    }

    /// Return the span for an expression already inserted into a body.
    pub(in crate::lowering) fn body_expr_span(body: &Body, expr: smelt_hir::ExprId) -> Span {
        let root_span = body
            .block_at(body.root)
            .or_else(|| body.blocks.first())
            .map_or(Span::new(FileId(0), 0, 0), |block| block.span);
        body.expr_at(expr).map_or(root_span, |expr| expr.span)
    }

    /// The source array destructuring reads from: an erased value becomes the
    /// list of its first `count` items (all with a rest element).
    ///
    /// JavaScript destructures through the iterator protocol, not by index:
    /// `const [a, b] = gen` steps `gen` twice. Indexing an erased generator,
    /// Set or Map read `undefined` for every item. Only a source of unknown
    /// static type needs this: a typed list, tuple or string keeps its indexed
    /// reads, which are what its iteration yields.
    ///
    /// A compiler-introduced slot that holds nothing but the value being
    /// destructured (the `for...of` item, a destructured parameter's
    /// `__paramN`) takes the items in place (an erased array, still `unknown`)
    /// rather than a second erased local. A user variable is never
    /// overwritten: `const [a] = gen; gen.next()` must still see the generator.
    pub(in crate::lowering) fn erased_destructuring_source(
        &mut self,
        value: smelt_hir::ExprId,
        count: Option<usize>,
        body: &mut Body,
        block: smelt_hir::BlockId,
        span: Span,
    ) -> smelt_hir::ExprId {
        let value_ty = Self::expr_ty(body, value);
        if !matches!(self.ctx.krate.types.get(value_ty), Some(Type::Unknown)) {
            return value;
        }
        let for_item = self.intern_synthesized_name("__smelt_for_item");
        let item_local = match usize::try_from(value.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .map(|expr| &expr.kind)
        {
            Some(ExprKind::Local(local))
                if usize::try_from(local.0)
                    .ok()
                    .and_then(|index| body.locals.get(index))
                    .is_some_and(|decl| {
                        decl.name.is_some_and(|name| {
                            name == for_item
                                || self
                                    .ctx
                                    .krate
                                    .symbols
                                    .get(name)
                                    .is_some_and(|text| text.starts_with("__param"))
                        })
                    }) =>
            {
                Some(*local)
            }
            _ => None,
        };
        let Some(local) = item_local else {
            let list_ty = self.ctx.krate.types.intern(Type::List(value_ty));
            return body.push_expr(Expr {
                kind: ExprKind::ErasedIterableTake { value, count },
                ty: list_ty,
                span,
            });
        };
        let taken = body.push_expr(Expr {
            kind: ExprKind::ErasedIterableTake { value, count },
            ty: value_ty,
            span,
        });
        let target = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: value_ty,
            span,
        });
        body.push_stmt_to_block(
            block,
            Stmt::Assign {
                target,
                value: taken,
            },
        );
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: value_ty,
            span,
        })
    }

    /// Collect source names introduced by a binding pattern.
    pub(in crate::lowering) fn binding_pattern_names(
        pattern: &BindingPattern<'_>,
        names: &mut Vec<String>,
    ) {
        match pattern {
            BindingPattern::BindingIdentifier(binding) => {
                names.push(binding.name.as_str().to_owned());
            }
            BindingPattern::ObjectPattern(object) => {
                for property in &object.properties {
                    Self::binding_pattern_names(&property.value, names);
                }
                if let Some(rest) = &object.rest {
                    Self::binding_pattern_names(&rest.argument, names);
                }
            }
            BindingPattern::ArrayPattern(array) => {
                for element in array.elements.iter().flatten() {
                    Self::binding_pattern_names(element, names);
                }
                if let Some(rest) = &array.rest {
                    Self::binding_pattern_names(&rest.argument, names);
                }
            }
            BindingPattern::AssignmentPattern(assign) => {
                Self::binding_pattern_names(&assign.left, names);
            }
        }
    }
}
