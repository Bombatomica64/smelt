//! The arguments of a call that names a class's own code: `new C(..)`,
//! `super(..)` and `super.method(..)`.
//!
//! They bind as the arguments of any call do. The arguments from a rest
//! parameter on are one new list, and a spread contributes its elements. A
//! constructor is known from the class item, or, for a class that is not
//! lowered yet, from the prepass over the declarations
//! (`collect_class_constructor_param_types`).

use oxc::ast::ast::Argument;
use smelt_hir::{Body, ExprId, FunctionType, Item, Symbol, Type, TypeId};

use super::{DeclaredParams, ModuleBuilder, RestParam};
use crate::SmeltError;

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
                params: params.types.clone(),
                rest: params.rest,
                required_params: None,
                mutable_params: Vec::new(),
                return_ty: list_ty,
                is_async: false,
                may_throw: false,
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
}
