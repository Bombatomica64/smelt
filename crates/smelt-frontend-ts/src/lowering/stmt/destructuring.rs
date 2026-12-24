//! Destructuring patterns: `let { a, b: [c] } = value` and parameter patterns,
//! lowered to one local declaration per bound name.

use crate::SmeltError;
use crate::context::ObjectUse;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::js_text::{has_lone_surrogate, js_str_literal};
use oxc::ast::ast::{BindingPattern, Expression, PropertyKey};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, FileId, Literal, LocalDecl, Pattern, Span, Stmt, Type,
};

/// How an object pattern names a property.
#[derive(Clone, Copy)]
pub(in crate::lowering) enum PatternKey<'key, 'ast> {
    /// `{ key: target }` or `{ [key]: target }`.
    Property {
        /// The key as written.
        key: &'key PropertyKey<'ast>,
        /// Whether it stands in brackets.
        computed: bool,
    },
    /// `{ name }`.
    Name(&'key str),
}

/// What an array pattern reads its elements of.
pub(in crate::lowering) struct ArrayPatternSource {
    /// The list, tuple or text.
    pub(in crate::lowering) receiver: smelt_hir::ExprId,
    /// The types of its elements.
    items: ArrayPatternItems,
    /// The pattern.
    span: Span,
}

/// The types of the elements an array pattern reads.
enum ArrayPatternItems {
    /// One type per position.
    Tuple(Vec<smelt_hir::TypeId>),
    /// One type for every position.
    List(smelt_hir::TypeId),
}

/// The default of a pattern's element (`= value`).
pub(in crate::lowering) struct PatternDefault<'def, 'ast> {
    /// The default as written.
    pub(in crate::lowering) value: &'def Expression<'ast>,
    /// The type it is written for.
    pub(in crate::lowering) hint: Option<smelt_hir::TypeId>,
    /// Whether the checker gives the target a type other than `unknown`.
    pub(in crate::lowering) concrete: bool,
    /// The element with its default.
    pub(in crate::lowering) span: Span,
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
        // Destructuring a missing record entry throws, as any other use of it as
        // an object does.
        let value = match pattern {
            BindingPattern::ObjectPattern(_) => {
                value.map(|value| self.present_value(value, &ObjectUse::Destructure, body))
            }
            BindingPattern::ArrayPattern(_) => {
                value.map(|value| self.present_value(value, &ObjectUse::Iterate, body))
            }
            _ => value,
        };
        match pattern {
            BindingPattern::BindingIdentifier(binding) => {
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
            BindingPattern::ObjectPattern(object) => {
                let Some(receiver) = value else {
                    return Err(SmeltError::unsupported(
                        self.span(object.span.start, object.span.end),
                        "object destructuring requires an initializer",
                    ));
                };
                self.locate_pattern_source(
                    receiver,
                    self.span(object.span.start, object.span.end),
                    body,
                );
                let mut omitted_keys = Vec::new();
                for property in &object.properties {
                    let key = PatternKey::Property {
                        key: &property.key,
                        computed: property.computed,
                    };
                    let span = self.span(property.span.start, property.span.end);
                    let (extracted, omitted_key) =
                        self.object_pattern_property(receiver, key, span, body)?;
                    omitted_keys.push(omitted_key);
                    let ty = Self::expr_ty(body, extracted);
                    self.binding_declaration(
                        &property.value,
                        Some(extracted),
                        Some(ty),
                        mutable,
                        body,
                        block,
                    )?;
                }
                if let Some(rest) = &object.rest {
                    self.object_rest_binding_declaration(
                        &rest.argument,
                        receiver,
                        &omitted_keys,
                        body,
                        block,
                    )?;
                }
                Ok(())
            }
            BindingPattern::ArrayPattern(array) => {
                let Some(value) = value else {
                    return Err(SmeltError::unsupported(
                        self.span(array.span.start, array.span.end),
                        "array destructuring requires an initializer",
                    ));
                };
                let count = array.rest.is_none().then_some(array.elements.len());
                let span = self.span(array.span.start, array.span.end);
                let source = self.array_pattern_source(value, count, span, body, block)?;
                for (idx, element) in array.elements.iter().enumerate() {
                    let Some(element) = element else {
                        continue;
                    };
                    let span = self.span(element.span().start, element.span().end);
                    let extracted = self.array_pattern_item(&source, idx, span, body)?;
                    let item_ty = Self::expr_ty(body, extracted);
                    self.binding_declaration(
                        element,
                        Some(extracted),
                        Some(item_ty),
                        mutable,
                        body,
                        block,
                    )?;
                }
                if let Some(rest) = &array.rest {
                    let span = self.span(rest.span.start, rest.span.end);
                    let extracted =
                        self.array_pattern_rest(&source, array.elements.len(), span, body)?;
                    let rest_ty = Self::expr_ty(body, extracted);
                    self.binding_declaration(
                        &rest.argument,
                        Some(extracted),
                        Some(rest_ty),
                        mutable,
                        body,
                        block,
                    )?;
                }
                Ok(())
            }
            BindingPattern::AssignmentPattern(assign) => {
                let hint = annotated_ty
                    .and_then(|ty| self.non_nullish_type(ty))
                    .or(annotated_ty);
                let default = PatternDefault {
                    value: &assign.right,
                    hint,
                    concrete: self.checker_types_concretely(assign.left.span()),
                    span: self.span(assign.span.start, assign.span.end),
                };
                let value = self.pattern_default(value, &default, body, block)?;
                let ty = Self::expr_ty(body, value);
                self.binding_declaration(&assign.left, Some(value), Some(ty), mutable, body, block)
            }
        }
    }

    /// Give the source of an object pattern the pattern's own span where it has
    /// no expression of its own (a nested pattern's part of a value): the
    /// checker types the pattern itself.
    pub(in crate::lowering) fn locate_pattern_source(
        &self,
        source: smelt_hir::ExprId,
        pattern_span: Span,
        body: &mut Body,
    ) {
        let value_span = Self::body_expr_span(body, source);
        let untyped = self.ts_facts.is_some_and(|facts| {
            facts
                .type_id_at(&self.path, value_span.start, value_span.end)
                .is_none()
        });
        if untyped && let Some(expr) = body.expr_at_mut(source) {
            expr.span = pattern_span;
        }
    }

    /// The property `key` an object pattern reads of `receiver`, and the key a
    /// rest element after it leaves out.
    pub(in crate::lowering) fn object_pattern_property(
        &mut self,
        receiver: smelt_hir::ExprId,
        key: PatternKey<'_, '_>,
        span: Span,
        body: &mut Body,
    ) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let receiver_ty = Self::expr_ty(body, receiver);
        let (field, omitted_key) = match key {
            // A key holding a lone surrogate has no field spelling, so it
            // reads by its exact runtime key, as a computed key does.
            PatternKey::Property { key, computed }
                if computed
                    || matches!(key, PropertyKey::StringLiteral(literal) if has_lone_surrogate(literal.value)) =>
            {
                let index = self.property_key_index_expression(key, body)?;
                let ty = self.dynamic_field_type(receiver_ty);
                let read = body.push_expr(Expr {
                    kind: ExprKind::Index { receiver, index },
                    ty,
                    span,
                });
                return Ok((self.record_lookup(read, body), index));
            }
            PatternKey::Property { key, .. } => (
                self.property_key_symbol(key)?,
                self.object_destructuring_static_key_expr(key, body)?,
            ),
            PatternKey::Name(name) => {
                let ty = self.ctx.krate.types.intern(Type::String);
                let text = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(name.to_owned())),
                    ty,
                    span,
                });
                (self.intern_source_name(name), text)
            }
        };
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
            return Ok((extracted, omitted_key));
        }
        if self.element_count_member(receiver_ty, &field_name) {
            let ty = self.ctx.krate.types.intern(Type::Float);
            let count = body.push_expr(Expr {
                kind: ExprKind::Len { operand: receiver },
                ty,
                span,
            });
            return Ok((count, omitted_key));
        }
        let ty = self.class_field_type(receiver_ty, field)?;
        let read = body.push_expr(Expr {
            kind: ExprKind::Field { receiver, field },
            ty,
            span,
        });
        Ok((self.record_lookup(read, body), omitted_key))
    }

    /// What an array pattern at `span` reads of `value`: the elements it takes
    /// from an iterable, or the list, tuple or text itself. `count` is how many
    /// elements the pattern names, `None` with a rest element.
    pub(in crate::lowering) fn array_pattern_source(
        &mut self,
        value: smelt_hir::ExprId,
        count: Option<usize>,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<ArrayPatternSource, SmeltError> {
        // An iterable that is not a list (a generator, an object with
        // `[Symbol.iterator]()`) gives the elements the pattern reads.
        let value = self.destructured_iterable(value, count, span, body)?;
        let mut receiver = self.erased_destructuring_source(value, count, body, block, span);
        let mut receiver_ty = Self::expr_ty(body, receiver);
        if let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(receiver_ty).cloned() {
            receiver = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: receiver },
                ty: inner,
                span,
            });
            receiver_ty = inner;
        }
        let items = match self.ctx.krate.types.get(receiver_ty).cloned() {
            Some(Type::Tuple(items)) => ArrayPatternItems::Tuple(items),
            _ => ArrayPatternItems::List(self.index_type(receiver_ty)?),
        };
        Ok(ArrayPatternSource {
            receiver,
            items,
            span,
        })
    }

    /// Element `index` of what an array pattern reads: `undefined` past the end
    /// of a list.
    pub(in crate::lowering) fn array_pattern_item(
        &mut self,
        source: &ArrayPatternSource,
        index: usize,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let (kind, ty) = match &source.items {
            ArrayPatternItems::Tuple(items) => {
                let Some(item_ty) = items.get(index).copied() else {
                    return Err(SmeltError::unsupported(
                        span,
                        "array destructuring index is outside tuple type",
                    ));
                };
                let tuple = source.receiver;
                (ExprKind::TupleIndex { tuple, index }, item_ty)
            }
            &ArrayPatternItems::List(item_ty) => {
                let position = self.pattern_position(index, source.span, body)?;
                let kind = ExprKind::Index {
                    receiver: source.receiver,
                    index: position,
                };
                let ty = Type::Optional(item_ty, smelt_hir::Absence::Undefined);
                (kind, self.ctx.krate.types.intern(ty))
            }
        };
        Ok(body.push_expr(Expr { kind, ty, span }))
    }

    /// The elements an array pattern's rest element takes: a new list of all of
    /// them from `start` on.
    pub(in crate::lowering) fn array_pattern_rest(
        &mut self,
        source: &ArrayPatternSource,
        start: usize,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let items = match &source.items {
            &ArrayPatternItems::List(item_ty) => {
                let ty = self.ctx.krate.types.intern(Type::List(item_ty));
                let start = self.pattern_position(start, span, body)?;
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ListSlice {
                        list: source.receiver,
                        start: Some(start),
                        end: None,
                    },
                    ty,
                    span,
                }));
            }
            ArrayPatternItems::Tuple(items) => items,
        };
        let mut unique = Vec::new();
        for item in items.get(start..).unwrap_or_default() {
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
        let mut taken = Vec::new();
        for (index, ty) in items.iter().copied().enumerate().skip(start) {
            taken.push(body.push_expr(Expr {
                kind: ExprKind::TupleIndex {
                    tuple: source.receiver,
                    index,
                },
                ty,
                span,
            }));
        }
        Ok(body.push_expr(Expr {
            kind: ExprKind::ListLit(taken),
            ty,
            span,
        }))
    }

    /// The position `index` of an array pattern, as the number that reads it.
    fn pattern_position(
        &mut self,
        index: usize,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let index = u32::try_from(index).map_err(|err| {
            SmeltError::unsupported(
                span,
                format!("array destructuring index is too large: {err}"),
            )
        })?;
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(f64::from(index))),
            ty,
            span,
        }))
    }

    /// The part `value` of a destructured value where it is not `undefined`,
    /// else the pattern's default, evaluated only then. Without a `value` the
    /// default is all there is.
    pub(in crate::lowering) fn pattern_default(
        &mut self,
        value: Option<smelt_hir::ExprId>,
        default: &PatternDefault<'_, '_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = default.span;
        let null = value.and_then(|value| {
            let types = &self.ctx.krate.types;
            let value_ty = Self::expr_ty(body, value);
            let (base, undefined, null) = smelt_hir::type_normalize::peel_optional(types, value_ty);
            let nullable = null && types.get(base) != Some(&Type::Unknown);
            nullable.then_some((value, base, undefined))
        });
        if let Some((value, base, undefined)) = null {
            if undefined {
                return self.default_beside_null(value, base, default, body);
            }
            // Never `undefined`: the default never applies.
            return Ok(value);
        }
        let fallback = self.expression_with_hint(default.value, body, default.hint)?;
        let fallback_ty = Self::expr_ty(body, fallback);
        let Some(value) = value else {
            return Ok(fallback);
        };
        let value_ty = Self::expr_ty(body, value);
        let types = &self.ctx.krate.types;
        if types.get(value_ty).is_some_and(Type::is_bare_absent) {
            return Ok(fallback);
        }
        if types.get(value_ty) == Some(&Type::Unknown) {
            if default.concrete {
                // The checker types the binding concretely: the value was
                // erased upstream (an unmodeled declaration), and the
                // default's type is the recovered one.
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::OptionalCoalesce {
                        optional: value,
                        fallback,
                    },
                    ty: fallback_ty,
                    span,
                }));
            }
            // `const { x = true } = rec` with `rec: Record<string, unknown>`
            // binds `x: unknown`, as TypeScript types it: a present value of
            // ANY type wins over the default. Typing the binding from the
            // default asserted `"t"` to `true`. The binding stays at the
            // source's own `unknown` (the declared dynamic boundary), and the
            // default joins it.
            let fallback = Self::fallback_at_type(fallback, fallback_ty, value_ty, body);
            return Ok(self.default_when_undefined(value, fallback, value_ty, span, body, block));
        }
        let Some(non_null_ty) = self.non_nullish_type(value_ty) else {
            return Ok(value);
        };
        if self.ctx.krate.types.get(non_null_ty) == Some(&Type::Unknown) {
            if default.concrete {
                // As above, for an optional erased value.
                let optional = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value },
                    ty: smelt_hir::type_normalize::optional_of(
                        &mut self.ctx.krate.types,
                        fallback_ty,
                    ),
                    span: Self::body_expr_span(body, value),
                });
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::OptionalCoalesce { optional, fallback },
                    ty: fallback_ty,
                    span,
                }));
            }
            // `unknown | undefined`: the binding is `unknown` (see above), not
            // the default's type.
            let fallback = Self::fallback_at_type(fallback, fallback_ty, non_null_ty, body);
            // An absent `Option` is `undefined`; a present one still holds a
            // tagged value that may be `undefined`.
            let undefined = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Undefined),
                ty: non_null_ty,
                span,
            });
            let present = body.push_expr(Expr {
                kind: ExprKind::OptionalCoalesce {
                    optional: value,
                    fallback: undefined,
                },
                ty: non_null_ty,
                span,
            });
            return Ok(self.default_when_undefined(
                present,
                fallback,
                non_null_ty,
                span,
                body,
                block,
            ));
        }
        // The default's type either already fits the element type (equal,
        // numerically compatible, or a member of an element union that can
        // inject it) or it does not. In the latter case the JavaScript binding
        // is the *union* of the element and default types: `const [s, n = 0] =
        // str.split('e')` types `n` as `string | number`, the string element
        // defaulting to the numeric `0`. Force-asserting a numeric default to a
        // `String` element would leave a runtime `f64` statically typed as
        // `String`; unify into the union instead and let the coercion seam
        // inject each arm.
        let (fallback, ty) = self.default_joined(fallback, non_null_ty, body);
        Ok(body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce {
                optional: value,
                fallback,
            },
            ty,
            span,
        }))
    }

    /// `fallback` beside a present value of type `present_ty`, and the type
    /// that holds either.
    fn default_joined(
        &mut self,
        fallback: smelt_hir::ExprId,
        present_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) -> (smelt_hir::ExprId, smelt_hir::TypeId) {
        let fallback_ty = Self::expr_ty(body, fallback);
        if fallback_ty == present_ty || self.numeric_type_compatible(present_ty, fallback_ty) {
            return (fallback, present_ty);
        }
        if matches!(self.ctx.krate.types.get(present_ty), Some(Type::Union(_))) {
            let asserted = Self::fallback_at_type(fallback, fallback_ty, present_ty, body);
            return (asserted, present_ty);
        }
        let unified = Type::Union(vec![present_ty, fallback_ty]);
        (fallback, self.ctx.krate.types.intern(unified))
    }

    /// The default of a `base | null | undefined` value: `null` is kept, as it
    /// is a value like any other, and only `undefined` takes the default.
    fn default_beside_null(
        &mut self,
        value: smelt_hir::ExprId,
        base: smelt_hir::TypeId,
        default: &PatternDefault<'_, '_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let types = &mut self.ctx.krate.types;
        let kept_ty = smelt_hir::type_normalize::rebuild_optional(types, base, false, true);
        let optional_ty = smelt_hir::type_normalize::admit_undefined(types, kept_ty);
        let value_ty = Self::expr_ty(body, value);
        let optional = if value_ty == optional_ty {
            value
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty: optional_ty,
                span: Self::body_expr_span(body, value),
            })
        };
        let fallback = self.expression_with_hint(default.value, body, Some(kept_ty))?;
        let fallback_base = self.non_nullish_type(Self::expr_ty(body, fallback));
        let ty = match fallback_base {
            Some(other)
                if other != base
                    && !self.numeric_type_compatible(base, other)
                    && !matches!(self.ctx.krate.types.get(base), Some(Type::Union(_))) =>
            {
                let types = &mut self.ctx.krate.types;
                let unified = types.intern(Type::Union(vec![base, other]));
                smelt_hir::type_normalize::rebuild_optional(types, unified, false, true)
            }
            _ => kept_ty,
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::OptionalDefault { optional, fallback },
            ty,
            span: default.span,
        }))
    }
    /// Whether the TS7 checker gives the binding or target at `span` a type
    /// other than `unknown`/`any`. One whose value Smelt sees as erased but the
    /// checker types concretely was erased upstream, not declared dynamic.
    /// `false` without facts, where the declared `unknown` is taken at its word.
    pub(in crate::lowering) fn checker_types_concretely(&self, span: oxc::span::Span) -> bool {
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

    /// `value === undefined ? fallback : value` for a tagged `unknown` value:
    /// a destructuring default applies to `undefined` only, so a present
    /// `null` (or `0`, `""`) is kept, and the default is evaluated only when
    /// it applies. `value` is read once, through a temporary.
    fn default_when_undefined(
        &mut self,
        value: smelt_hir::ExprId,
        fallback: smelt_hir::ExprId,
        unknown_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::ExprId {
        let temp = body.push_local(LocalDecl {
            name: None,
            ty: unknown_ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(temp));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty: unknown_ty,
                value: Some(value),
            },
        );
        let read = |arena: &mut Body| {
            arena.push_expr(Expr {
                kind: ExprKind::Local(temp),
                ty: unknown_ty,
                span,
            })
        };
        let tested = read(body);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let cond_value = body.push_expr(Expr {
            kind: ExprKind::UnknownIs {
                value: tested,
                kind: smelt_hir::UnknownKind::Undefined,
            },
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
            ty: unknown_ty,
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
        pattern: &BindingPattern<'_>,
        receiver: smelt_hir::ExprId,
        omitted_keys: &[smelt_hir::ExprId],
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let rest = self.object_pattern_rest(receiver, omitted_keys, body, block);
        let rest_ty = Self::expr_ty(body, rest);
        self.binding_declaration(pattern, Some(rest), Some(rest_ty), false, body, block)
    }

    /// The properties an object pattern's rest element takes: a copy of
    /// `receiver` without the keys the pattern read before it.
    pub(in crate::lowering) fn object_pattern_rest(
        &mut self,
        receiver: smelt_hir::ExprId,
        omitted_keys: &[smelt_hir::ExprId],
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::ExprId {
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
