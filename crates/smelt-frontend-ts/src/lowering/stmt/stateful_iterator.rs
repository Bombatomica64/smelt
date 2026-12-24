//! Iterator object literals with state: a record whose methods are bound.
//!
//! ```ts
//! [Symbol.iterator](): Iterator<number> {
//!   return { cur: this.lo, next() { return this.cur < 3 ? { value: this.cur++, done: false } : { value: 0, done: true }; } };
//! }
//! ```
//!
//! An iterator literal holding only `next`/`return`/`throw` that do not read
//! `this` is adapted member by member (`stmt::iterator_protocol`). One with
//! state members, or whose protocol methods read their own `this`, is what a
//! hand port writes as a small struct with methods: it is built as a record
//! (decision A1, `docs/design/decisions-2026-11.md`):
//!
//! * each state member is a field of the type its value lowers to (a value of
//!   no static type is refused rather than erased);
//! * `next` and `return` are fields typed by the slot: a function answering
//!   the slot's step `IteratorResult<T, R>`, so their step literals are typed
//!   exactly as in a member-by-member iterator;
//! * a protocol method reading its own `this` is bound to the record
//!   (`expr::bound_methods`): `this.cur++` is a field write of the record.
//!
//! The record (a synthesized struct named by its shape,
//! `ModuleBuilder::mint_anonymous_record`) then goes through the adapter every
//! record or class whose `next()` answers `IteratorResult<T, R>` goes through
//! (`iterator_value_at_slot`), so each resume command is one call of the
//! matching bound method.
//!
//! Requirements: behavior, `for...of`, spread, destructuring and `next()`
//! calls see the values Node sees, and an early exit calls `return()` on the
//! same state (`node-parity/iterator_literal_state.ts`); type preservation,
//! the state fields and the step type are the declared or inferred ones, with
//! nothing erased. Not covered: a protocol method declaring parameters
//! (`next(sent)`, `throw(e)`) that reads `this`, and members besides the
//! protocol's that are functions; both are refused.

use crate::lowering::expr::bound_methods::DeferredMethod;
use crate::lowering::{Body, Expr, ExprKind, ModuleBuilder, SmeltError, Type};
use oxc::ast::ast::{Expression, ObjectExpression, ObjectPropertyKind, PropertyKind};
use oxc::span::GetSpan;
use smelt_hir::{ExprId, Field, TypeId, Visibility};

impl ModuleBuilder<'_> {
    /// Lower `object`, an iterator literal with state or with protocol
    /// methods reading `this`, in the `Iterator<T, R>` slot `generator_ty`
    /// whose step function type is `step_fn` (see the module docs).
    ///
    /// # Errors
    /// Unsupported for a shape the module docs list as not covered.
    pub(in crate::lowering) fn stateful_iterator_literal(
        &mut self,
        object: &ObjectExpression<'_>,
        generator_ty: TypeId,
        step_fn: TypeId,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let refuse = |this: &Self, at: oxc::span::Span, why: &str| {
            Err(SmeltError::unsupported(
                this.span(at.start, at.end),
                format!("an iterator object literal {why} is not lowered yet"),
            ))
        };
        let mut entries = Vec::new();
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        for property in &object.properties {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return refuse(self, object.span, "with a spread member");
            };
            // A function-valued `[Symbol.iterator]` is accepted and not kept,
            // as in a member-by-member iterator literal.
            if property.computed
                && self.is_symbol_iterator_key(&property.key)
                && matches!(
                    property.value,
                    Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
                )
            {
                continue;
            }
            let Some(name) = Self::literal_key_name(&property.key) else {
                return refuse(
                    self,
                    property.span,
                    "with a computed member besides `[Symbol.iterator]`",
                );
            };
            if property.kind != PropertyKind::Init || property.computed {
                return refuse(self, property.span, "with an accessor or a computed member");
            }
            let field = self.intern_source_name(name);
            let span = self.span(property.span.start, property.span.end);
            let key = self.object_property_key_expr(property, body)?;
            let is_function = matches!(
                property.value,
                Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
            );
            let field_ty = if matches!(name, "next" | "return" | "throw") {
                match &property.value {
                    Expression::FunctionExpression(function)
                        if crate::lowering::own_this::function_reads_own_this(function) =>
                    {
                        if !function.params.items.is_empty()
                            || function.params.rest.is_some()
                            || function.generator
                            || function.r#async
                        {
                            return refuse(
                                self,
                                property.span,
                                &format!("whose `{name}` reads `this` and declares parameters"),
                            );
                        }
                        let placeholder = self.method_placeholder(step_fn, property.span, body);
                        methods.push(DeferredMethod {
                            placeholder,
                            function,
                            span: property.span,
                            field: name.to_owned(),
                            field_ty: step_fn,
                            half: None,
                            unbound_ty: Some(step_fn),
                        });
                        entries.push((key, placeholder));
                    }
                    value => {
                        let lowered = self.expression_with_hint(value, body, Some(step_fn))?;
                        if Self::expr_ty(body, lowered) != step_fn {
                            return Err(SmeltError::unsupported(
                                Self::body_expr_span(body, lowered),
                                "an iterator's `next`/`return`/`throw` must be a function answering its `IteratorResult<T>`",
                            ));
                        }
                        entries.push((key, lowered));
                    }
                }
                step_fn
            } else {
                if is_function {
                    return refuse(
                        self,
                        property.value.span(),
                        "with methods besides `next`, `return` and `throw`",
                    );
                }
                let lowered = self.expression_with_hint(&property.value, body, None)?;
                let ty = Self::expr_ty(body, lowered);
                if self.type_mentions_unknown(ty) {
                    return refuse(
                        self,
                        property.span,
                        "with a state member of no static type (annotate it, e.g. `as number[]`)",
                    );
                }
                entries.push((key, lowered));
                ty
            };
            fields.push(Field {
                name: field,
                ty: field_ty,
                visibility: Visibility::Public,
                optional: false,
                span,
            });
        }
        let record_ty = self.mint_anonymous_record(fields, Vec::new());
        if !matches!(
            self.ctx.krate.types.get(record_ty),
            Some(Type::Class { .. })
        ) {
            return refuse(self, object.span, "whose record type could not be formed");
        }
        let record = body.push_expr(Expr {
            kind: ExprKind::DictLit(entries),
            ty: record_ty,
            span: self.span(object.span.start, object.span.end),
        });
        let record = if methods.is_empty() {
            record
        } else {
            self.self_bound_record(record, record_ty, methods, object.span, body)?
        };
        let adapted = self.iterator_value_at_slot(record, Some(generator_ty), body)?;
        if Self::expr_ty(body, adapted) != generator_ty {
            return refuse(
                self,
                object.span,
                "whose record the iterator adapter cannot drive",
            );
        }
        Ok(adapted)
    }
}
