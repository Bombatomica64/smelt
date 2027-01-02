//! `super.member`: the base class's own member, run on `this`.
//!
//! A read of `this.method` would find the override the subclass declares, so
//! the call names the base declaration's item directly and passes `this` as its
//! receiver. Codegen renders such a call through an inherited copy of the base
//! method on the subclass, since the subclass's own method of that name is the
//! override.
//!
//! An accessor is the same call: `super.label` runs the getter the nearest
//! ancestor declares, and `super.label = v` (also `+=`, `++`, a destructuring
//! target) its setter. `super.method` read as a value is a function that
//! calls the ancestor's method on `this`, which is how `this.method` read as
//! a value binds (`docs/design/decisions-2026-11.md`, section A).
//!
//! In a static member `super` is the base CLASS. `super.count` reads that
//! class's static, and `super.make()` runs its static method with the same
//! `this` (`StaticMember::Super`).

use oxc::ast::ast::{CallExpression, Expression};
use smelt_hir::{
    Body, CaptureMode, ClosureCapture, ClosureExpr, ClosureThis, Expr, ExprId, ExprKind,
    FunctionType, Item, ItemId, Literal, LocalDecl, Param, ParameterList, Span, Stmt, Symbol, Type,
    TypeId,
};
use std::collections::HashMap;

use crate::SmeltError;
use crate::lowering::DeclaredParams;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::spread_arguments::CallArg;
use crate::lowering::support::source_spelling;

/// What an ancestor declares under the name `super.name` reads.
enum SuperMember {
    /// A method.
    Method(ItemId),
    /// An accessor, with the halves it has.
    Accessor {
        /// The getter.
        getter: Option<ItemId>,
        /// The setter.
        setter: Option<ItemId>,
    },
}

impl ModuleBuilder<'_> {
    /// Lower `super.method(args)` as a call of the nearest ancestor's `method`
    /// item with `this` as its receiver; `None` for any other call.
    pub(in crate::lowering) fn super_method_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let Expression::Super(super_expr) = &member.object else {
            return Ok(None);
        };
        let this =
            self.identifier_expression("this", super_expr.span.start, super_expr.span.end, body)?;
        let Some(Type::Class { name: own, .. }) =
            self.ctx.krate.types.get(Self::expr_ty(body, this)).cloned()
        else {
            return Ok(None);
        };
        let name = member.property.name.as_str();
        let span = self.span(call.span.start, call.span.end);
        let (item, at_base) = match self.super_member(own, name, span)? {
            Some((SuperMember::Method(item), at_base)) => (item, at_base),
            // `super.ask(n)` where `ask` is a getter calls what it returns.
            Some((SuperMember::Accessor { .. }, _)) => {
                let read = self.super_member_read(&member.object, name, member.span, body)?;
                return read.map_or(Ok(None), |callee| {
                    self.callable_member_value_call(call, callee, body)
                });
            }
            None => return Ok(None),
        };
        let Item::Function(function) = self.item_ref(item) else {
            return Ok(None);
        };
        let declared_return = function.return_ty;
        // The item's parameters start with its receiver.
        let rest = function.rest.and_then(|rest| rest.checked_sub(1));
        let mut types = function
            .params
            .iter()
            .skip(1)
            .map(|param| param.ty)
            .collect::<Vec<_>>();
        for ty in &mut types {
            *ty = self.substitute_type_params(*ty, &at_base);
        }
        let params = DeclaredParams { types, rest };
        let return_ty = self.substitute_type_params(declared_return, &at_base);
        let callee_ty = self.item_expr_type(item, span)?;
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(item, self.source_call_type_args(call)),
            ty: callee_ty,
            span,
        });
        let hints = call
            .arguments
            .iter()
            .enumerate()
            .map(|(at, argument)| {
                let fixed = ParameterList {
                    types: params
                        .types
                        .get(..params.rest.unwrap_or(params.types.len()))
                        .unwrap_or_default(),
                    rest: None,
                };
                self.argument_slot(&CallArg::Source(argument), fixed, at)
            })
            .collect::<Vec<_>>();
        let mut args =
            self.declared_arguments(&params, &call.arguments, &hints, call.span, body)?;
        args.insert(0, this);
        let answer = body.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty: return_ty,
            span,
        });
        let own_ty = Self::expr_ty(body, this);
        let member_name = self.intern_source_name(name);
        Ok(Some(self.super_at_this_type(
            answer,
            own_ty,
            member_name,
            body,
        )))
    }

    /// The member `name` of the nearest ancestor of the class `own` that
    /// declares it, and what the ancestor's type parameters are in `own`. An
    /// accessor hides whatever a further ancestor declares under the name,
    /// also when it has only one half.
    fn super_member(
        &mut self,
        own: Symbol,
        name: &str,
        span: Span,
    ) -> Result<Option<(SuperMember, HashMap<Symbol, TypeId>)>, SmeltError> {
        let mut next = self.classes.base_of_symbol(own).cloned().or_else(|| {
            self.class_by_symbol(own)
                .and_then(|class| Some((class.base?, class.base_args.clone())))
        });
        // A chain is finite, but a malformed one must not loop.
        for _ in 0..64_u32 {
            let Some((class, args)) = next else {
                return Ok(None);
            };
            let Some(declared) = self.class_by_symbol(class) else {
                return Ok(None);
            };
            let spelled = |symbol| source_spelling(&self.ctx.krate, symbol) == Some(name);
            let method = declared.methods.iter().copied().find(|method| {
                matches!(self.item_ref(*method), Item::Function(function) if spelled(function.name))
            });
            let accessor = declared
                .descriptors
                .iter()
                .find(|descriptor| !descriptor.is_static && spelled(descriptor.name));
            let member = method.map(SuperMember::Method).or_else(|| {
                accessor.map(|accessor| SuperMember::Accessor {
                    getter: accessor.getter,
                    setter: accessor.setter,
                })
            });
            let type_params = declared.type_params.clone();
            let further = declared.base.map(|base| (base, declared.base_args.clone()));
            let at_base = self.type_argument_substitution(&type_params, &args, span)?;
            if let Some(member) = member {
                return Ok(Some((member, at_base)));
            }
            next = further.map(|(base, base_args)| {
                let base_args = base_args
                    .into_iter()
                    .map(|arg| self.substitute_type_params(arg, &at_base))
                    .collect();
                (base, base_args)
            });
        }
        Ok(None)
    }

    /// Lower the member `name` of `super`: a call of the ancestor's getter,
    /// or its method as a function bound to `this`. The setter behind it is
    /// kept for [`Self::super_store`]. `None` when `object` is not `super` or
    /// no ancestor declares such a member (a field, which the checker refuses
    /// through `super`).
    pub(in crate::lowering) fn super_member_read(
        &mut self,
        object: &Expression<'_>,
        name: &str,
        member_span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Expression::Super(super_expr) = object else {
            return Ok(None);
        };
        // In a static member `super` is a class, not an instance.
        if self.static_initializer_this().is_some() {
            return Ok(None);
        }
        let this =
            self.identifier_expression("this", super_expr.span.start, super_expr.span.end, body)?;
        let Some(Type::Class { name: own, .. }) =
            self.ctx.krate.types.get(Self::expr_ty(body, this)).cloned()
        else {
            return Ok(None);
        };
        let span = self.span(member_span.start, member_span.end);
        let Some((member, at_base)) = self.super_member(own, name, span)? else {
            return Ok(None);
        };
        let (getter, setter) = match member {
            SuperMember::Method(item) => {
                return self.super_method_value(item, this, &at_base, span, body);
            }
            SuperMember::Accessor { getter, setter } => (getter, setter),
        };
        if let Some(setter) = setter {
            let callee = Expr {
                kind: ExprKind::Item(setter, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                ty: self.item_expr_type(setter, span)?,
                span,
            };
            if let Some(receiver) = body.expr_at(this).cloned() {
                self.super_setters.insert(span, (callee, receiver));
            }
        }
        let Some(getter) = getter else {
            // Only a setter: a write stores its parameter's type, and a read
            // answers `undefined`.
            let written = match setter.map(|setter| self.item_ref(setter)) {
                Some(Item::Function(function)) => function.params.last().map(|param| param.ty),
                _ => None,
            };
            let ty = match written {
                Some(ty) => self.substitute_type_params(ty, &at_base),
                None => self.ctx.krate.types.intern(Type::UNDEFINED),
            };
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Undefined),
                ty,
                span,
            })));
        };
        let Item::Function(function) = self.item_ref(getter) else {
            return Ok(None);
        };
        let declared_return = function.return_ty;
        let ty = self.substitute_type_params(declared_return, &at_base);
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(getter, smelt_hir::TypeArguments::SYNTHESIZED_USE),
            ty: self.item_expr_type(getter, span)?,
            span,
        });
        let own_ty = Self::expr_ty(body, this);
        let read = body.push_expr(Expr {
            kind: ExprKind::Call {
                callee,
                args: vec![this],
            },
            ty,
            span,
        });
        let member_name = self.intern_source_name(name);
        Ok(Some(self.super_at_this_type(
            read,
            own_ty,
            member_name,
            body,
        )))
    }

    /// The base class `object` names when it is `super` in a static member:
    /// its registry key, and the class whose static method is being lowered,
    /// which bounds the `this` a method of the base runs with (none in a
    /// static field's initializer).
    pub(in crate::lowering) fn static_super_class(
        &self,
        object: &Expression<'_>,
    ) -> Option<(String, Option<Symbol>)> {
        if !matches!(object, Expression::Super(_)) {
            return None;
        }
        let own = self.static_initializer_this()?;
        let (base, _) = self.classes.base(&own)?;
        let base = source_spelling(&self.ctx.krate, *base)?.to_owned();
        let own = self.static_method_this.as_ref().map(|(_, own)| *own);
        Some((base, own))
    }

    /// The ancestor's method `item` as a function value that calls it on
    /// `this`, which it captures.
    fn super_method_value(
        &mut self,
        item: ItemId,
        this: ExprId,
        at_base: &HashMap<Symbol, TypeId>,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some((&ExprKind::Local(this_local), this_ty)) =
            body.expr_at(this).map(|expr| (&expr.kind, expr.ty))
        else {
            return Ok(None);
        };
        let Item::Function(function) = self.item_ref(item).clone() else {
            return Ok(None);
        };
        let mut inner = Body::new(None, span);
        let this_symbol = self.ctx.krate.symbols.intern("this");
        let inner_this = inner.push_local(LocalDecl {
            name: Some(this_symbol),
            ty: this_ty,
            mutable: false,
            span,
        });
        let mut args = vec![inner.push_expr(Expr {
            kind: ExprKind::Local(inner_this),
            ty: this_ty,
            span,
        })];
        let mut params = Vec::new();
        // The item's own receiver comes first.
        for param in function.params.iter().skip(1) {
            let ty = self.substitute_type_params(param.ty, at_base);
            let local = inner.push_local(LocalDecl {
                name: Some(param.name),
                ty,
                mutable: false,
                span: param.span,
            });
            inner.params.push(local);
            params.push(Param {
                name: param.name,
                local,
                ty,
                span: param.span,
            });
            args.push(inner.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty,
                span: param.span,
            }));
        }
        let base_return_ty = self.substitute_type_params(function.return_ty, at_base);
        let callee = inner.push_expr(Expr {
            kind: ExprKind::Item(item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
            ty: self.item_expr_type(item, span)?,
            span,
        });
        let call = inner.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty: base_return_ty,
            span,
        });
        let call = self.super_at_this_type(call, this_ty, function.name, &mut inner);
        let return_ty = Self::expr_ty(&inner, call);
        inner.push_stmt(Stmt::Return(Some(call)));
        let inner = self.ctx.krate.push_body(inner);
        let rest = function.rest.map(|index| index.saturating_sub(1));
        let required_params = function
            .required_params
            .map(|required| required.saturating_sub(1));
        let ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            rest,
            required_params,
            params: params.iter().map(|param| param.ty).collect(),
            return_ty,
            ..function.function_type()
        }));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params,
                rest,
                required_params,
                return_ty,
                captures: vec![ClosureCapture {
                    source_local: this_local,
                    body_local: Some(inner_this),
                    symbol: this_symbol,
                    ty: this_ty,
                    mode: CaptureMode::ByRef,
                }],
                body: inner,
                name: None,
                length: function.length.map(smelt_hir::FunctionLength::Declared),
                function_item: None,
                this_binding: ClosureThis::Forwarded,
                span,
            }),
            ty,
            span,
        })))
    }

    /// The statement storing `value` in `target` when `target` is a member of
    /// `super` with a setter: the call of that setter on `this`.
    pub(in crate::lowering) fn super_store(
        &mut self,
        target: ExprId,
        value: ExprId,
        body: &mut Body,
    ) -> Option<Stmt> {
        let span = Self::body_expr_span(body, target);
        let (callee, receiver) = self.super_setters.get(&span).cloned()?;
        let callee = body.push_expr(callee);
        let receiver = body.push_expr(receiver);
        Some(Stmt::Expr(body.push_expr(Expr {
            kind: ExprKind::Call {
                callee,
                args: vec![receiver, value],
            },
            ty: self.ctx.krate.types.intern(Type::UNDEFINED),
            span,
        })))
    }
}
