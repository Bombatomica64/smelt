//! Methods of an object literal bound to the record they belong to.
//!
//! `{ n: 0, inc() { this.n++; return this.n; } }` built as a record struct
//! (an annotated slot's record type, or the record the checker infers for an
//! unannotated binding) has `inc` as a function-typed field. JavaScript gives
//! the method its `this` from the call (`counter.inc()`), which a typed record
//! cannot carry through a call of its field. What a team porting by hand
//! writes instead is a method that holds its object: the record is built, and
//! each method that reads its own `this` captures that record and is stored
//! into its field (in Rust, `Rc::new_cyclic` or a store right after
//! construction). That is this lowering:
//!
//! ```text
//! { let %o: R = R { n: 0, inc: <method placeholder> };
//!   %o.inc = function () { .. this.n .. }    // `this` is %o, captured
//!   %o }
//! ```
//!
//! The method's `this` is the record local itself (bound in scope as `this`
//! while the method is lowered, as a class method installed as a field binds
//! its instance), so every read and write through it is typed. The closure is
//! stored only into its own record's field, which is the shape
//! `smelt-codegen-rust`'s `emitter::weak_receiver` recognises: the capture is
//! a weak back-reference to the record's cell, so the record and its methods
//! form no `Rc` cycle, and a method copied out of its field pins the record
//! (`smelt_pin_receiver`) so it keeps the object it was built with.
//!
//! An accessor of the literal is bound the same way: its getter and its setter
//! are stored into the accessor field (`Crate::accessor_fields`) once the
//! record exists. A getter that reads no `this` and has no setter beside it
//! needs no record and is built in place.
//!
//! # Requirements
//!
//! - **Behavior**: a call of the method through its record (`c.inc()`, also
//!   through an interface or a view of the record) sees and writes that
//!   record, as Node does. Documented divergence (`docs/design/decisions-2026-11.md`,
//!   section A): a method read off the object (`const f = c.inc; f()`) or
//!   copied by spread (`{ ...c }`) keeps the ORIGINAL object as `this`, where
//!   JavaScript gives a detached call `undefined` and a spread copy's call the
//!   copy.
//! - **Type preservation**: `this` in the method is the record type `R`; no
//!   value of the method is erased for being reached through `this`.
//! - Property values are evaluated in source order, as before: only methods
//!   are deferred, and creating a function runs no source code.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::{Body, Expr, ExprKind, ModuleBuilder, SmeltError, Stmt, Type};
use oxc::ast::ast::{Function, ObjectProperty, PropertyKey, PropertyKind};
use smelt_hir::{AccessorHalf, ExprId, FunctionType, LocalDecl, Pattern, TypeId};

/// A method of a literal under construction whose body reads its own `this`,
/// lowered once the record it binds to exists.
pub(in crate::lowering) struct DeferredMethod<'r, 'a> {
    /// The placeholder the method's entry holds until it is bound.
    pub(in crate::lowering) placeholder: ExprId,
    /// The method's function.
    pub(in crate::lowering) function: &'r Function<'a>,
    /// The property's source span.
    pub(in crate::lowering) span: oxc::span::Span,
    /// The record field the method is stored into.
    pub(in crate::lowering) field: String,
    /// The field's function type, the method's contextual type.
    pub(in crate::lowering) field_ty: TypeId,
    /// The half of an accessor property the function is; `None` for a method.
    pub(in crate::lowering) half: Option<AccessorHalf>,
    /// The contextual type of the method when the literal is built as
    /// something other than the record.
    pub(in crate::lowering) unbound_ty: Option<TypeId>,
}

impl ModuleBuilder<'_> {
    /// The function type of the record field `property` lands in, when
    /// `property` is a method (or `key: function () {..}`) reading its own
    /// `this` and the literal is built under the record type `object_hint`:
    /// such a method is bound to the record ([module docs](self)).
    pub(in crate::lowering) fn bound_method_field<'r, 'a>(
        &mut self,
        property: &'r ObjectProperty<'a>,
        object_hint: Option<TypeId>,
    ) -> Option<(&'r Function<'a>, String, TypeId)> {
        let oxc::ast::ast::Expression::FunctionExpression(function) = &property.value else {
            return None;
        };
        if property.computed || !crate::lowering::own_this::function_reads_own_this(function) {
            return None;
        }
        // A generator's `this` is read when it is resumed, not when it is
        // called; it keeps the call-supplied receiver.
        if function.generator {
            return None;
        }
        // A method that declares its `this` runs on any object of that type
        // (`target.get.call(instance)`), not only on this record.
        let written = if property.method {
            property.span
        } else {
            function.span
        };
        if self
            .ts_facts
            .is_some_and(|facts| facts.declares_receiver(&self.path, written.start, written.end))
        {
            return None;
        }
        let hint = object_hint?;
        if !matches!(self.ctx.krate.types.get(hint), Some(Type::Class { .. })) {
            return None;
        }
        let field = match &property.key {
            PropertyKey::StaticIdentifier(identifier) => identifier.name.as_str().to_owned(),
            PropertyKey::StringLiteral(literal) => literal.value.as_str()?.to_owned(),
            _ => return None,
        };
        let declared_ty = self.object_property_value_hint(property, object_hint)?;
        // An optional method (`rename?(to: string): void`) the literal writes
        // is a function.
        let field_ty = match self.ctx.krate.types.get(declared_ty) {
            Some(Type::Optional(present, _)) => *present,
            _ => declared_ty,
        };
        matches!(self.ctx.krate.types.get(field_ty), Some(Type::Function(_))).then_some((
            function.as_ref(),
            field,
            field_ty,
        ))
    }

    /// The function type of the accessor `property` (a `get` or a `set`) and
    /// the name of the record field it answers, when the literal is built under
    /// the record type `object_hint` and the accessor has to know its record:
    /// it reads its own `this`, or `paired` says the property has both
    /// functions ([module docs](self)).
    pub(in crate::lowering) fn bound_accessor_field<'r, 'a>(
        &mut self,
        property: &'r ObjectProperty<'a>,
        object_hint: Option<TypeId>,
        paired: bool,
    ) -> Option<(&'r Function<'a>, String, TypeId)> {
        let oxc::ast::ast::Expression::FunctionExpression(function) = &property.value else {
            return None;
        };
        if property.computed
            || !(paired || crate::lowering::own_this::function_reads_own_this(function))
        {
            return None;
        }
        // At a union slot the literal is one of its records.
        let record_slot = match self.ctx.krate.types.get(object_hint?) {
            Some(Type::Class { .. }) => true,
            Some(Type::Union(arms)) => arms
                .iter()
                .any(|arm| matches!(self.ctx.krate.types.get(*arm), Some(Type::Class { .. }))),
            _ => false,
        };
        if !record_slot {
            return None;
        }
        let field = property.key.static_name()?.into_cow_str()?.into_owned();
        let value_ty = self.object_property_value_hint(property, object_hint)?;
        let (params, return_ty) = if property.kind == PropertyKind::Get {
            (Vec::new(), value_ty)
        } else {
            let nothing = self
                .ctx
                .krate
                .types
                .intern(Type::None(smelt_hir::Absence::Undefined));
            (vec![value_ty], nothing)
        };
        let function_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Function(FunctionType::new(params, return_ty)));
        Some((function.as_ref(), field, function_ty))
    }

    /// The placeholder a bound method's field holds until the method is
    /// stored into it (`Rvalue::MethodPlaceholder`).
    pub(in crate::lowering) fn method_placeholder(
        &self,
        field_ty: TypeId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> ExprId {
        body.push_expr(Expr {
            kind: ExprKind::MethodPlaceholder,
            ty: field_ty,
            span: self.span(span.start, span.end),
        })
    }

    /// `function` as the `half` of an accessor property whose type for it is
    /// `slot` (`ExprKind::AccessorFunction`).
    pub(in crate::lowering) fn accessor_function(
        &self,
        half: AccessorHalf,
        function: ExprId,
        slot: TypeId,
        body: &mut Body,
    ) -> ExprId {
        let span = body
            .expr_at(function)
            .map_or_else(|| self.span(0, 0), |expr| expr.span);
        body.push_expr(Expr {
            kind: ExprKind::AccessorFunction {
                half,
                slot,
                function,
            },
            ty: slot,
            span,
        })
    }

    /// Bind each of `methods` to the record `record` builds (of type
    /// `record_ty`): the record goes into a local, each method is lowered with
    /// `this` bound to that local and stored into its field, and the block
    /// answers the local ([module docs](self)).
    pub(in crate::lowering) fn self_bound_record(
        &mut self,
        record: ExprId,
        record_ty: TypeId,
        methods: Vec<DeferredMethod<'_, '_>>,
        literal_span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let span = self.span(literal_span.start, literal_span.end);
        let block = body.push_block(span);
        let local = body.push_local(LocalDecl {
            name: None,
            ty: record_ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty: record_ty,
                value: Some(record),
            },
        );
        for method in methods {
            let method_span = self.span(method.span.start, method.span.end);
            // The method's `this` is the record: bound in scope for its body
            // (and kept there, as a class method installed as a field keeps
            // its instance), restored afterwards.
            let prior = self.scope.bind("this".to_owned(), local);
            self.keep_enclosing_this = true;
            let value = self.function_expression_value(
                method.function,
                Some(method.field_ty),
                method.span,
                body,
            );
            self.keep_enclosing_this = false;
            match prior {
                Some(prior) => {
                    self.scope.bind("this".to_owned(), prior);
                }
                None => self.scope.unbind("this"),
            }
            let mut value = value?;
            if let Some(half) = method.half {
                value = self.accessor_function(half, value, method.field_ty, body);
            }
            let receiver = body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: record_ty,
                span: method_span,
            });
            let field = self.intern_source_name(&method.field);
            let target = body.push_expr(Expr {
                kind: ExprKind::Field { receiver, field },
                ty: method.field_ty,
                span: method_span,
            });
            body.push_stmt_to_block(block, Stmt::Assign { target, value });
        }
        let tail = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: record_ty,
            span,
        });
        if let Some(slot) = usize::try_from(block.0)
            .ok()
            .and_then(|index| body.blocks.get_mut(index))
        {
            slot.tail = Some(tail);
        }
        Ok(body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty: record_ty,
            span,
        }))
    }
}
