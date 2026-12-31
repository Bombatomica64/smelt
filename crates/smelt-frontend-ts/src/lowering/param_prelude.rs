//! The prelude of a function body: each parameter's default, then its pattern.
//!
//! JavaScript binds parameters left to right when a call starts. An omitted or
//! `undefined` argument first takes the parameter's default, evaluated in the
//! callee, and only then does a destructuring pattern read it, so
//! `({ a }: T = { a: 1 }, b = a)` sees both. Every function form (declaration,
//! local function, expression, arrow, closure, method, constructor) records its
//! parameters as [`BoundParam`]s and lowers them here.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::checker_types::checker_type_admits_undefined;
use oxc::ast::ast::{BindingPattern, Expression, FormalParameter};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, Expr, ExprKind, LocalDecl, LocalId, Pattern, Span, Stmt, Symbol, Type, TypeId,
    UnknownKind,
};

/// A parameter whose value the body still has to default or destructure.
pub(in crate::lowering) struct BoundParam<'src> {
    /// What the source binds it to.
    pattern: &'src BindingPattern<'src>,
    /// The default to apply ([`ModuleBuilder::parameter_default`]).
    default: Option<&'src Expression<'src>>,
    /// The local that receives the argument.
    local: LocalId,
    /// The type the argument arrives at.
    ty: TypeId,
    /// The name of the received local.
    name: Symbol,
    /// The parameter in the source.
    span: Span,
}

impl<'src> BoundParam<'src> {
    /// The prelude step of the parameter received in `local`, or `None` when
    /// the received value is the binding.
    pub(in crate::lowering) fn new(
        param: &'src FormalParameter<'src>,
        default: Option<&'src Expression<'src>>,
        (local, ty): (LocalId, TypeId),
        (name, span): (Symbol, Span),
    ) -> Option<Self> {
        let received = matches!(param.pattern, BindingPattern::BindingIdentifier(_));
        (default.is_some() || !received).then_some(Self {
            pattern: &param.pattern,
            default,
            local,
            ty,
            name,
            span,
        })
    }

    /// The prelude step that destructures the value received in `local`.
    pub(in crate::lowering) const fn pattern(
        pattern: &'src BindingPattern<'src>,
        (local, ty): (LocalId, TypeId),
        (name, span): (Symbol, Span),
    ) -> Self {
        Self {
            pattern,
            default: None,
            local,
            ty,
            name,
            span,
        }
    }

    /// What the source binds the parameter to.
    pub(in crate::lowering) const fn destructured(&self) -> &'src BindingPattern<'src> {
        self.pattern
    }

    /// The default the prelude evaluates, whose reads a closure captures.
    pub(in crate::lowering) const fn default(&self) -> Option<&'src Expression<'src>> {
        self.default
    }
}

impl ModuleBuilder<'_> {
    /// The default the body applies to a parameter of type `ty`, if any.
    ///
    /// The parameter then admits `undefined`, and the default replaces it. One
    /// equal to the type's zero value ([`Self::initializer_is_type_zero_default`])
    /// leaves a type without an `undefined` as it is: a call passes the zero
    /// value itself for an omitted or `undefined` argument.
    pub(in crate::lowering) fn parameter_default<'src>(
        &self,
        param: &'src FormalParameter<'src>,
        ty: TypeId,
    ) -> Option<&'src Expression<'src>> {
        let initializer = param.initializer.as_deref()?;
        if matches!(initializer, Expression::Identifier(identifier) if identifier.name == "undefined")
        {
            return None;
        }
        let (_, admits_undefined, _) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        (admits_undefined || !self.initializer_is_type_zero_default(initializer, ty))
            .then_some(initializer)
    }

    /// The type `param` of type `ty` arrives at, with the default its body
    /// applies: the type admits `undefined` when there is one. An erased one
    /// ([`Self::holds_undefined`]) already does.
    pub(in crate::lowering) fn defaulted_parameter_abi<'src>(
        &mut self,
        param: &'src FormalParameter<'src>,
        ty: TypeId,
    ) -> (TypeId, Option<&'src Expression<'src>>) {
        let default = self.parameter_default(param, ty);
        let abi = if default.is_some() && !self.holds_undefined(ty) {
            smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty)
        } else {
            ty
        };
        (abi, default)
    }

    /// Whether a value of type `ty` is held erased, `undefined` included, so
    /// that an optional slot of that type needs no `Option` around it.
    pub(in crate::lowering) fn holds_undefined(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown))
            || self.class_type_erases_to_unknown(ty)
    }

    /// The name and span of the local that receives `param`, the function's
    /// parameter `index`: its own, or a synthetic one for a pattern.
    pub(in crate::lowering) fn received_param_name(
        &mut self,
        param: &FormalParameter<'_>,
        index: usize,
    ) -> (Symbol, Span) {
        match &param.pattern {
            BindingPattern::BindingIdentifier(binding) => (
                self.intern_source_name(binding.name.as_str()),
                self.span(binding.span.start, binding.span.end),
            ),
            _ => (
                self.synthetic_param_symbol(index),
                self.span(param.span.start, param.span.end),
            ),
        }
    }

    /// Lower the parameters in source order. Every one is lowered even when an
    /// earlier one fails; the first error is returned.
    pub(in crate::lowering) fn bind_parameters(
        &mut self,
        params: Vec<BoundParam<'_>>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let mut result = Ok(());
        for param in params {
            let bound = self.bind_parameter(&param, body);
            result = result.and(bound);
        }
        result
    }

    /// Apply one parameter's default, then bind its pattern.
    fn bind_parameter(
        &mut self,
        param: &BoundParam<'_>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let (local, ty) = match param.default {
            Some(default) => self.apply_parameter_default(param, default, body)?,
            None => (param.local, param.ty),
        };
        if let BindingPattern::BindingIdentifier(binding) = param.pattern {
            self.scope.bind(binding.name.to_string(), local);
            return Ok(());
        }
        let value = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span: param.span,
        });
        let root = body.root;
        self.binding_declaration(param.pattern, Some(value), Some(ty), false, body, root)
    }

    /// Whether the value of `default` may be `undefined`, so that the parameter
    /// may be `undefined` in the body all the same (`tail = o.domain`).
    fn default_may_be_undefined(&self, default: &Expression<'_>) -> bool {
        let span = default.span();
        self.ts_facts.is_some_and(|facts| {
            facts
                .type_id_at(&self.path, span.start, span.end)
                .is_some_and(|id| checker_type_admits_undefined(facts, id))
        })
    }

    /// Bind `param ?? default` to a local of the parameter's own type.
    ///
    /// Later defaults may read this one, and JavaScript evaluates it once per
    /// call, in the callee.
    fn apply_parameter_default(
        &mut self,
        param: &BoundParam<'_>,
        default: &Expression<'_>,
        body: &mut Body,
    ) -> Result<(LocalId, TypeId), SmeltError> {
        let Some(&Type::Optional(inner_ty, _)) = self.ctx.krate.types.get(param.ty) else {
            return self.replace_undefined_parameter(param, default, body);
        };
        let still_optional = self.default_may_be_undefined(default);
        let bound_ty = if still_optional { param.ty } else { inner_ty };
        let fallback = self.expression_with_hint(default, body, Some(bound_ty))?;
        let optional = body.push_expr(Expr {
            kind: ExprKind::Local(param.local),
            ty: param.ty,
            span: param.span,
        });
        // `x: T | null = d`, or an erased or generic `x` that may hold a `null`:
        // `??` would replace the `null` too, and only `undefined` selects a default.
        let (base, _, admits_null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, param.ty);
        let keeps_null = admits_null
            || still_optional
            || self.holds_undefined(base)
            || self.holds_type_param(base);
        let kind = if keeps_null {
            ExprKind::OptionalDefault { optional, fallback }
        } else {
            ExprKind::OptionalCoalesce { optional, fallback }
        };
        let value = body.push_expr(Expr {
            kind,
            ty: bound_ty,
            span: param.span,
        });
        let applied = body.push_local(LocalDecl {
            name: Some(param.name),
            ty: bound_ty,
            mutable: true,
            span: param.span,
        });
        if self.type_is_known_date_value(bound_ty) {
            self.scope.mark_date_value(applied);
        }
        let pat = body.push_pattern(Pattern::Binding(applied));
        let root = body.root;
        body.push_stmt_to_block(
            root,
            Stmt::Let {
                pat,
                ty: bound_ty,
                value: Some(value),
            },
        );
        Ok((applied, bound_ty))
    }

    /// Assign the default to an erased parameter that holds `undefined`.
    ///
    /// The value and its absence are one erased value, so the parameter itself
    /// receives the default: there is no other type to bind it at.
    fn replace_undefined_parameter(
        &mut self,
        param: &BoundParam<'_>,
        default: &Expression<'_>,
        body: &mut Body,
    ) -> Result<(LocalId, TypeId), SmeltError> {
        let place = Expr {
            kind: ExprKind::Local(param.local),
            ty: param.ty,
            span: param.span,
        };
        let received = body.push_expr(place.clone());
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let absent = body.push_expr(Expr {
            kind: ExprKind::UnknownIs {
                value: received,
                kind: UnknownKind::Undefined,
            },
            ty: bool_ty,
            span: param.span,
        });
        let then_block = body.push_block(param.span);
        let value = self.with_stmt_block(then_block, |this| {
            this.expression_with_hint(default, body, Some(param.ty))
        })?;
        // An object literal is built as the erased value it is stored as.
        if let Some(literal) = usize::try_from(value.0)
            .ok()
            .and_then(|index| body.exprs.get_mut(index))
            && matches!(literal.kind, ExprKind::DictLit(_))
        {
            literal.ty = param.ty;
        }
        let target = body.push_expr(place);
        body.push_stmt_to_block(then_block, Stmt::Assign { target, value });
        let root = body.root;
        body.push_stmt_to_block(
            root,
            Stmt::If {
                cond: absent,
                then_block,
                else_block: None,
            },
        );
        Ok((param.local, param.ty))
    }
}
