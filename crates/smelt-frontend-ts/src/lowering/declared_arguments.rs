//! The arguments of a call that names a class's own code: `new C(..)`,
//! `super(..)` and `super.method(..)`.
//!
//! They bind as the arguments of any call do. The arguments from a rest
//! parameter on are one new list, and a spread contributes its elements. A
//! constructor is known from the class item, or, for a class that is not
//! lowered yet, from the prepass over the declarations
//! (`collect_class_constructor_param_types`).

use oxc::ast::ast::Argument;
use smelt_hir::{
    Body, ClosureCapture, ClosureExpr, Expr, ExprId, ExprKind, FunctionLength, FunctionType, Item,
    LocalDecl, LocalId, Param, Span, Stmt, Symbol, Type, TypeId,
};

use super::expr::array_literals::SpreadPiece;
use super::{DeclaredParams, ModuleBuilder, RestParam};
use crate::SmeltError;

/// What the function standing for a class at a constructor type is, beside the
/// slot's signature.
pub(in crate::lowering) struct SlotConstructor {
    /// The value it holds, for a class that is another at each evaluation.
    pub(in crate::lowering) capture: Option<ClosureCapture>,
    /// The class's `name`.
    pub(in crate::lowering) name: Option<Symbol>,
    /// The class's `length`.
    pub(in crate::lowering) length: Option<usize>,
    /// The class, where this function is its value: every such function is then
    /// one value, which the class read as an object equals.
    pub(in crate::lowering) item: Option<smelt_hir::ItemId>,
}

impl ModuleBuilder<'_> {
    /// The parameters of the constructor of `class`, after the `hidden` leading
    /// ones no source argument binds. Empty for a class nothing is known of.
    pub(in crate::lowering) fn constructor_params(
        &mut self,
        class: Symbol,
        hidden: usize,
    ) -> DeclaredParams {
        self.known_constructor_params(class, hidden)
            .unwrap_or_default()
    }

    /// [`Self::constructor_params`], or `None` for a class nothing is known of.
    ///
    /// A class that declares no constructor takes what its base takes.
    pub(in crate::lowering) fn known_constructor_params(
        &mut self,
        class: Symbol,
        hidden: usize,
    ) -> Option<DeclaredParams> {
        let declared = self
            .class_by_symbol(class)
            .and_then(|found| found.constructor)
            .and_then(|constructor| match self.item_ref(constructor) {
                Item::Function(function) => Some(DeclaredParams {
                    types: function
                        .params
                        .iter()
                        .skip(hidden)
                        .map(|param| param.ty)
                        .collect(),
                    rest: function.rest.and_then(|rest| rest.checked_sub(hidden)),
                }),
                _ => None,
            });
        if let Some(params) =
            declared.or_else(|| self.ctx.class_constructor_params.get(&class).cloned())
        {
            return Some(params);
        }
        if self.class_by_symbol(class).is_some() {
            return None;
        }
        let (base, base_args) = self.ctx.class_bases.get(&class).cloned()?;
        (base != class).then(|| self.base_constructor_params(base, &base_args, hidden))
    }

    /// Lower the source `arguments` of a call to a callee with `params`, one
    /// value for each parameter they reach.
    ///
    /// `hints` types each argument where the caller knows more than the
    /// declaration: the parameters at the constructed instance.
    pub(in crate::lowering) fn declared_arguments(
        &mut self,
        params: &DeclaredParams,
        arguments: &[Argument<'_>],
        hints: &[Option<TypeId>],
        source_span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<Vec<ExprId>, SmeltError> {
        let span = self.span(source_span.start, source_span.end);
        let hint_at = |index: usize| hints.get(index).copied().flatten();
        let spread = arguments.iter().any(Argument::is_spread);
        let rest = params.rest.and_then(|index| {
            let list_ty = hint_at(index).or_else(|| params.types.get(index).copied())?;
            match self.ctx.krate.types.get(list_ty) {
                Some(Type::List(item_ty)) => Some((index, list_ty, *item_ty)),
                _ => None,
            }
        });
        let Some((index, list_ty, item_ty)) = rest else {
            if !spread {
                return arguments
                    .iter()
                    .enumerate()
                    .map(|(at, argument)| self.argument_with_hint(argument, body, hint_at(at)))
                    .collect();
            }
            let expanded = self.expanded_call_arguments(arguments, body)?;
            return self
                .distribute_trailing_list_spread(expanded, &params.types, body)?
                .into_iter()
                .enumerate()
                .map(|(at, argument)| self.lower_call_arg(argument, hint_at(at), body))
                .collect();
        };
        if spread {
            let function = FunctionType {
                rest: params.rest,
                ..FunctionType::new(params.types.clone(), list_ty)
            };
            return self.spread_closure_call_arguments(
                &function,
                Some(RestParam { index, item_ty }),
                (arguments, source_span),
                body,
            );
        }
        let mut lowered = Vec::with_capacity(index.saturating_add(1));
        let mut tail = Vec::new();
        for (at, argument) in arguments.iter().enumerate() {
            if at < index {
                lowered.push(self.argument_with_hint(argument, body, hint_at(at))?);
            } else {
                let item_hint = hint_at(index).map(|_| item_ty);
                tail.push(self.argument_with_hint(argument, body, item_hint)?);
            }
        }
        // Omitted optional parameters before the rest list are `undefined`.
        Self::fill_omitted_arguments(&mut lowered, params.types.get(..index), span, body);
        lowered.push(self.rest_argument_list(tail, list_ty, span, body));
        Ok(lowered)
    }

    /// The function of a constructor type `expected` that answers what
    /// `construct` builds from the value it holds, if any, and its parameters.
    pub(in crate::lowering) fn constructor_at_slot(
        &mut self,
        expected: &FunctionType,
        constructor: SlotConstructor,
        span: Span,
        body: &mut Body,
        construct: impl FnOnce(
            &mut Self,
            Option<ExprId>,
            &[(LocalId, TypeId)],
            &mut Body,
        ) -> Result<ExprId, SmeltError>,
    ) -> Result<ExprId, SmeltError> {
        let mut inner = Body::new(None, span);
        let mut held = None;
        let mut captures = Vec::new();
        if let Some(mut capture) = constructor.capture {
            let local = inner.push_local(LocalDecl {
                name: Some(capture.symbol),
                ty: capture.ty,
                mutable: false,
                span,
            });
            held = Some(Self::local_read(local, capture.ty, span, &mut inner));
            capture.body_local = Some(local);
            captures.push(capture);
        }
        let mut params = Vec::new();
        for (index, &ty) in expected.params.iter().enumerate() {
            let name = self.intern_source_name(&format!("arg{index}"));
            let local = inner.push_local(LocalDecl {
                name: Some(name),
                ty,
                mutable: false,
                span,
            });
            inner.params.push(local);
            params.push(Param {
                name,
                local,
                ty,
                span,
            });
        }
        let taken = params
            .iter()
            .map(|param| (param.local, param.ty))
            .collect::<Vec<_>>();
        let built = construct(self, held, &taken, &mut inner)?;
        let return_ty = Self::expr_ty(&inner, built);
        inner.push_stmt(Stmt::Return(Some(built)));
        let inner = self.ctx.krate.push_body(inner);
        let ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            rest: expected.rest,
            required_params: expected.required_params,
            ..FunctionType::new(expected.params.clone(), return_ty)
        }));
        Ok(body.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params,
                rest: expected.rest,
                required_params: expected.required_params,
                return_ty,
                captures,
                body: inner,
                name: constructor.name,
                length: constructor.length.map(FunctionLength::Declared),
                function_item: constructor.item,
                this_binding: if held.is_some() {
                    smelt_hir::ClosureThis::MadeClass
                } else {
                    smelt_hir::ClosureThis::Constructor
                },
                span,
            }),
            ty,
            span,
        }))
    }

    /// The arguments the constructor of `class`, after its `hidden` leading
    /// parameters, takes from `taken`, the parameters of a function of the
    /// type `slot`.
    ///
    /// They bind by position, as in JavaScript: a parameter from the slot's
    /// rest on is an element of that list, and absent past its end; the
    /// constructor's own rest gathers all that is left; what it has no
    /// parameter for is dropped.
    pub(in crate::lowering) fn constructor_arguments_at_slot(
        &mut self,
        class: Symbol,
        hidden: usize,
        slot: &FunctionType,
        taken: &[(LocalId, TypeId)],
        span: Span,
        body: &mut Body,
    ) -> Result<Vec<ExprId>, SmeltError> {
        let Some(params) = self.known_constructor_params(class, hidden) else {
            return Ok(taken
                .iter()
                .map(|&(local, ty)| Self::local_read(local, ty, span, body))
                .collect());
        };
        let fixed = slot.rest.unwrap_or(taken.len());
        let mut arguments = Vec::with_capacity(params.types.len());
        for (at, &ty) in params.types.iter().enumerate() {
            if params.rest != Some(at) {
                // An omitted argument leaves those after it omitted too, the
                // rest among them, as at a call that writes none of them.
                let Some(argument) = self.argument_at_slot(slot, taken, at, span, body) else {
                    break;
                };
                arguments.push(argument);
                continue;
            }
            let before = taken
                .get(at..fixed)
                .unwrap_or_default()
                .iter()
                .map(|&(local, local_ty)| Self::local_read(local, local_ty, span, body))
                .collect::<Vec<_>>();
            let Some(&(list, list_ty)) = slot.rest.and_then(|from| taken.get(from)) else {
                arguments.push(self.rest_argument_list(before, ty, span, body));
                break;
            };
            let mut left = Self::local_read(list, list_ty, span, body);
            if at > fixed {
                let start = self.usize_float_literal(at - fixed, span, body)?;
                left = body.push_expr(Expr {
                    kind: ExprKind::ListSlice {
                        list: left,
                        start: Some(start),
                        end: None,
                    },
                    ty: list_ty,
                    span,
                });
            }
            if !before.is_empty() {
                let written = oxc::span::Span::new(span.start, span.end);
                let pieces = before
                    .into_iter()
                    .map(SpreadPiece::Item)
                    .chain([SpreadPiece::Spread(left, written)])
                    .collect::<Vec<_>>();
                left = self.list_from_spread_pieces(&pieces, Some(ty), written, body)?;
            }
            arguments.push(left);
        }
        Ok(arguments)
    }

    /// The argument at position `at` of a call of a function of the type `slot`
    /// whose parameters are `taken`: one of them, or an element of its rest
    /// list. `None` past a slot without a rest.
    pub(in crate::lowering) fn argument_at_slot(
        &mut self,
        slot: &FunctionType,
        taken: &[(LocalId, TypeId)],
        at: usize,
        span: Span,
        body: &mut Body,
    ) -> Option<ExprId> {
        if let Some(from) = slot.rest.filter(|from| *from <= at) {
            let &(list, list_ty) = taken.get(from)?;
            if let Some(&Type::List(item_ty)) = self.ctx.krate.types.get(list_ty) {
                return Some(self.list_element((list, list_ty, item_ty), at - from, span, body));
            }
        }
        let &(local, ty) = taken.get(at)?;
        Some(Self::local_read(local, ty, span, body))
    }

    /// The value of `local`.
    fn local_read(local: LocalId, ty: TypeId, span: Span, body: &mut Body) -> ExprId {
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span,
        })
    }
}
