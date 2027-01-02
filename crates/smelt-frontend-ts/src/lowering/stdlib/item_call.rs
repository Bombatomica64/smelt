//! Direct calls of a named function: `f(..)` where `f` resolves to a module item.
//!
//! The decision runs in stages: resolve the item, pick its rest slot and overload,
//! lower the arguments, then settle the return type the call site sees.

use crate::lowering::erasure::NotNewErasure;
use crate::lowering::spread_arguments::CallArg;
use crate::lowering::{ModuleBuilder, RestParam};
use crate::{OverloadSignature, SmeltError};
use oxc::ast::ast::{Argument, Expression, ObjectPropertyKind};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, FunctionType, Item, ParameterList, Type, TypeParamDef,
};
use std::collections::HashMap;

/// What a resolved function item declares about its own call surface.
struct ItemCallee {
    /// The resolved function item.
    item: smelt_hir::ItemId,
    /// Declared parameter types, type parameters still raw.
    params: Vec<smelt_hir::TypeId>,
    /// Index of the item's own rest parameter.
    rest: Option<usize>,
    /// Declared count of required parameters, when it differs from `params`.
    required_params: Option<usize>,
    /// The implementation's declared return type.
    return_ty: smelt_hir::TypeId,
    /// Whether the item is declared `async`.
    is_async: bool,
    /// The item's own type parameters.
    type_params: Vec<TypeParamDef>,
}

impl ModuleBuilder<'_> {
    /// Call a bare name: an error constructor, a bound local, or a module item.
    pub(in crate::lowering) fn identifier_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_ident: &oxc::ast::ast::IdentifierReference<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.scope.is_bound(callee_ident.name.as_str()) {
            return self.bound_local_call(call, callee_ident, body);
        }
        let name = callee_ident.name.as_str();
        if smelt_stdlib::is_error_class_name(name) && self.names_host(name, name) {
            return self.error_construction(name, &call.arguments, call.span, body);
        }
        let Some(item) = self.items.get(callee_ident.name.as_str()).copied() else {
            return self.unresolved_callee_call(call, callee_ident, body);
        };
        let Some(callee) = self.item_callee(item) else {
            return self.non_function_item_call(call, callee_ident, item, body);
        };
        let named = (callee_ident.name.as_str(), callee_ident.span);
        self.function_item_call(call, named, &callee, body)
    }

    /// Call the item `item`, which `call` names `name` at the span beside it (a
    /// member of a module namespace is `namespace.member`); `None` when it is not
    /// a function.
    pub(in crate::lowering) fn named_item_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        named: (&str, oxc::span::Span),
        item: smelt_hir::ItemId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        self.item_callee(item)
            .map(|callee| self.function_item_call(call, named, &callee, body))
            .transpose()
    }

    /// What the function `item` declares; `None` when it is not a function.
    fn item_callee(&self, item: smelt_hir::ItemId) -> Option<ItemCallee> {
        let Item::Function(function) = self.item_ref(item) else {
            return None;
        };
        Some(ItemCallee {
            item,
            params: function
                .params
                .iter()
                .map(|param| param.ty)
                .collect::<Vec<_>>(),
            rest: function.rest,
            required_params: function.required_params,
            return_ty: function.return_ty,
            is_async: function.is_async,
            type_params: self.callee_own_type_params(item),
        })
    }

    /// Call a resolved function item: pick its rest slot and overload, lower the
    /// arguments, then settle the return type the call site sees.
    fn function_item_call<'a>(
        &mut self,
        call: &'a oxc::ast::ast::CallExpression<'a>,
        (name, named_at): (&str, oxc::span::Span),
        callee: &ItemCallee,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // The overload's own function where it has one (`decls/overload_bodies.rs`),
        // which is called like any other; the implementation otherwise, and for
        // a call the overload does not describe.
        let mut overload = self.resolved_overload(name, call.span)?;
        let resolved = self
            .ts_facts
            .filter(|_| overload.is_some())
            .and_then(|facts| facts.overload_call(&self.path, call.span.start, call.span.end));
        if let Some((resolved, passed)) =
            resolved.and_then(|resolved| Some((resolved, resolved.arguments.as_ref()?.len())))
            && passed < resolved.signature.min_argument_count
            && !self.call_suppresses_type_errors(call)
        {
            let needed = resolved.signature.min_argument_count;
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!(
                    "no overload of `{name}` matches this call: it passes {passed} argument(s) and needs {needed}"
                ),
            ));
        }
        // A call the checker resolved to an overload reaches a body typed at
        // its signature: the checker's answer binds what the arguments leave open.
        // So does a call of a generic function instantiated at its calls.
        let checked = overload.is_some();
        let claimed = overload.clone();
        let instance = Some(())
            .filter(|()| {
                !Self::call_has_spread_arguments(call) && !self.call_suppresses_type_errors(call)
            })
            .and_then(|()| {
                let own = self.instance_called(callee.item, overload.as_ref(), call.span)?;
                self.item_callee(own)
            });
        // A generic body's parameters, as the checker instantiated them for this
        // call: the type each argument is lowered at.
        let mut instantiated = None;
        let callee = instance.as_ref().map_or(callee, |instance| {
            let generic = overload.take().filter(|_| !instance.type_params.is_empty());
            instantiated = generic.zip(resolved).and_then(|(generic, resolved)| {
                let inferred = self.ts_facts.and_then(|facts| {
                    facts.instantiation(&self.path, call.span.start, call.span.end)
                });
                self.overload_at_call(&generic, resolved, inferred)
            });
            instance
        });
        let mut rest = self.declared_rest_param(call, name, callee);
        if rest.is_none() {
            rest = self.overload_rest_param(call, callee, overload.as_ref());
        }
        if callee
            .params
            .iter()
            .any(|param| self.concrete_type_requires_never_value(*param))
            && !Self::call_has_spread_arguments(call)
        {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "calls through function types with never parameters are not lowered",
            ));
        }
        let function_ty = FunctionType {
            rest: rest.map(|rest| rest.index),
            required_params: callee.required_params,
            is_async: callee.is_async,
            ..FunctionType::new(callee.params.clone(), callee.return_ty)
        };
        self.note_open_callbacks(call, &function_ty);
        let (mut args, dropped) =
            if rest.is_some() && call.arguments.iter().any(Argument::is_spread) {
                (
                    self.spread_closure_call_arguments(
                        &function_ty,
                        rest,
                        (&call.arguments, call.span),
                        body,
                    )?,
                    Vec::new(),
                )
            } else {
                self.positional_item_arguments(
                    call,
                    callee,
                    rest,
                    overload.as_ref(),
                    (instantiated.as_ref(), checked),
                    body,
                )?
            };
        // The arguments past the parameters run after the kept ones; with
        // none kept, before the call itself.
        let span = self.span(call.span.start, call.span.end);
        self.settle_list_arguments(&callee.params, &args, span, body);
        let dropped_before_call = if let Some(last) = args.last_mut() {
            *last = self.evaluate_dropped_arguments(*last, dropped, span, body)?;
            Vec::new()
        } else {
            dropped
        };
        // A single-signature generic function (`function shuffle<T>(arr:
        // readonly T[]): T[]`) has no overload entry, so its declared
        // return still carries the raw `TypeParam`. Instantiate it from
        // the lowered argument types the same way overload selection
        // does, so `shuffle([1, 2]).sort()` sees `number[]`, not `T[]`.
        let return_ty = if self.ctx.unchecked_generic_returns.contains(&callee.item) {
            // The callee returns an erased value as its `T`; the instantiation
            // is a promise its body never checks (`lowering::unchecked_returns`).
            self.erase_with(
                ErasureReason::ExplicitAny,
                "generic return fed by an erased value",
            )
        } else if let Some(overload) = overload.as_ref().filter(|_| instance.is_none()) {
            self.overload_call_return(overload, callee, &args, call, body)
        } else if let Some(evaluated) = claimed
            .as_ref()
            .filter(|_| instance.is_some())
            .and_then(|claimed| self.indexed_claim(claimed, callee.return_ty, &args, call, body))
        {
            evaluated
        } else {
            // A declared return that indexes a type parameter (`T[K]`) is
            // evaluated for this call from the return the item's callers read
            // (`ty/deferred_index.rs`); the erased declared return otherwise.
            let evaluated = self
                .ctx
                .deferred_returns
                .get(&callee.item)
                .copied()
                .and_then(|deferred| {
                    self.deferred_call_return(
                        &callee.type_params,
                        &callee.params,
                        &args,
                        deferred,
                        call,
                        body,
                    )
                });
            match evaluated {
                Some(evaluated) => evaluated,
                None => self.instantiated_call_return_at(
                    &callee.type_params,
                    &callee.params,
                    &args,
                    callee.return_ty,
                    (call, checked),
                    body,
                )?,
            }
        };
        // An overload's return may fall back to the implementation's, which
        // can spell the parts of a callable view; no call binds those.
        let return_ty = self.view_parts_at_bound(&callee.type_params, return_ty);
        let stated = return_ty;
        let return_ty = if self.is_claim(callee.return_ty, stated) {
            callee.return_ty
        } else {
            return_ty
        };
        let of_body = checked && instance.is_some();
        let type_args = self.call_type_args(callee.item, call, of_body, (&args, body));
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(callee.item, type_args),
            ty: self.ctx.krate.types.intern(Type::Function(function_ty)),
            span: self.span(named_at.start, named_at.end),
        });
        let call_expr = body.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty: return_ty,
            span,
        });
        let value =
            self.call_after_dropped_arguments(call_expr, dropped_before_call, span, body)?;
        // The body the call reaches may find no entry, which the checker does not say.
        if instance.is_some()
            && matches!(
                self.ctx.krate.types.get(return_ty),
                Some(Type::Optional(..))
            )
            && self.checker_says_present(call.span.start, call.span.end)
        {
            self.note_asserted_present(value, body);
        }
        Ok(if stated == return_ty {
            value
        } else {
            let asked = self.claim_at((call.span.start, call.span.end), stated);
            self.claim(value, asked, span, body)
        })
    }

    /// The overload's indexed return (`T[K]`), evaluated for this call, where
    /// it is one of the values of `answered`, the return of the body the call
    /// reaches: that body takes `key` as any string, where the call names one
    /// (`field(person, "age")` is the `number` of `name: string | age: number`).
    fn indexed_claim(
        &mut self,
        claimed: &OverloadSignature,
        answered: smelt_hir::TypeId,
        args: &[smelt_hir::ExprId],
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let deferred = claimed.deferred_return?;
        let evaluated = self.deferred_call_return(
            &claimed.type_params,
            &claimed.params,
            args,
            deferred,
            call,
            body,
        )?;
        (evaluated != answered && self.type_accepts_all_of(answered, evaluated))
            .then_some(evaluated)
    }

    /// The result of a call of the implementation `callee` with `args`, which
    /// resolved to `overload`: the overload's return, as far as the
    /// implementation returns it.
    fn overload_call_return(
        &mut self,
        overload: &OverloadSignature,
        callee: &ItemCallee,
        args: &[smelt_hir::ExprId],
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &Body,
    ) -> smelt_hir::TypeId {
        // The overload's parameters by argument, however the implementation
        // packs them.
        let mut params = Vec::new();
        let mut passed = Vec::new();
        for (index, arg) in args.iter().enumerate() {
            match body
                .exprs
                .get(usize::try_from(arg.0).unwrap_or(usize::MAX))
                .map(|expr| &expr.kind)
            {
                Some(ExprKind::ListLit(items)) if callee.rest == Some(index) => {
                    for (offset, item) in items.iter().enumerate() {
                        if let Some(param) = self.parameter_at(overload, index + offset) {
                            params.push(param);
                            passed.push(*item);
                        }
                    }
                }
                // A spread the call passes whole is the rest list itself.
                _ if callee.rest == Some(index) => {
                    if overload.rest == Some(index) {
                        params.extend(overload.params.get(index));
                        passed.push(*arg);
                    }
                }
                _ => {
                    if let Some(param) = self.parameter_at(overload, index) {
                        params.push(param);
                        passed.push(*arg);
                    }
                }
            }
        }
        let type_params = &overload.type_params;
        let evaluated = overload.deferred_return.and_then(|deferred| {
            self.deferred_call_return(type_params, &params, &passed, deferred, call, body)
        });
        if evaluated.is_none() && overload.deferred_return.is_some() {
            self.note_unevaluated_deferred_return(call.span);
        }
        let instantiated = || {
            let facts = self.ts_facts?;
            let resolved = facts.overload_call(&self.path, call.span.start, call.span.end)?;
            let inferred = facts.instantiation(&self.path, call.span.start, call.span.end);
            Some(
                self.overload_at_call(overload, resolved, inferred)?
                    .return_ty,
            )
        };
        let return_ty = evaluated.or_else(instantiated).unwrap_or_else(|| {
            let declared = overload.return_ty;
            let resolved = self.checker_call_type(call.span.start, call.span.end);
            let mut bindings = self.call_type_bindings(
                type_params,
                &params,
                &passed,
                (
                    declared,
                    (
                        &|builder: &ModuleBuilder<'_>, name: smelt_hir::Symbol, _| {
                            builder.mentions_type_param_named(declared, name)
                        },
                        &|_: &ModuleBuilder<'_>, _: smelt_hir::Symbol, _| true,
                    ),
                ),
                (call, resolved),
                body,
            );
            self.bind_unbound_argument_lists(type_params, &mut bindings);
            // A parameter still open stays so: the function a data-last call
            // returns takes it from where it is used. A call the checker types
            // as the source's `unknown` is one (`T` is `unknown` for
            // `ov(f: (v: unknown) => unknown, 0)`, whatever `0` alone says).
            // So is a value the arguments leave a part of open and the checker
            // knows whole: `R | F` of `first(text(), none)`, whose `none`
            // answers nothing, is `string | undefined`. A return the
            // declaration does not compute is no such part: the checker's is
            // what the overload claims there, which its body may not keep.
            let substituted = self.substitute_type_params(declared, &bindings);
            let is_value = !matches!(self.ctx.krate.types.get(declared), Some(Type::Function(_)))
                && !self.type_holds_erased_part(declared);
            let is_open = |builder: &ModuleBuilder<'_>, ty| {
                builder.type_holds_erased_part(ty)
                    || builder.overload_constraint_contains_unresolved_type_param(ty)
            };
            let known =
                resolved.filter(|ty| is_value && is_open(self, substituted) && !is_open(self, *ty));
            if self.checker_types_as_unknown(call.span.start, call.span.end) {
                resolved.unwrap_or(substituted)
            } else {
                known.unwrap_or(substituted)
            }
        });
        self.claim_the_body_keeps(callee, return_ty, args, call.span, body)
    }

    /// Whether a `@ts-expect-error` / `@ts-ignore` covers `call` or one of
    /// its arguments: TypeScript rejected it, so the overload it was matched
    /// to does not describe its arguments, and its body (typed as that
    /// overload says) cannot take them. The call reaches the implementation.
    fn call_suppresses_type_errors(&self, call: &oxc::ast::ast::CallExpression<'_>) -> bool {
        std::iter::once(call.span.start)
            .chain(
                call.arguments
                    .iter()
                    .map(|argument| GetSpan::span(argument).start),
            )
            .any(|start| self.has_ts_error_suppression_before(start))
    }

    /// The rest parameter a call of this item packs into, from the item itself or,
    /// failing that, from the name-keyed table.
    fn declared_rest_param(
        &self,
        call: &oxc::ast::ast::CallExpression<'_>,
        name: &str,
        callee: &ItemCallee,
    ) -> Option<RestParam> {
        let params = &callee.params;
        let item_rest = callee.rest;
        // The concretely resolved `item` is the source of truth for a rest
        // parameter. The name-keyed `function_rests` map is a fallback for
        // callees whose resolved item does not itself carry a rest index
        // (re-exported stubs, arrow bindings), but keying it on the bare
        // function name lets a rest slot from a *different* same-named
        // function in another module leak in — e.g. compat's
        // `delay(fn, wait, ...args)` contaminating promise `delay(ms,
        // options)`, synthesizing a spurious empty rest list for the
        // omitted `options`. So derive the rest from this item first, and
        // consult `function_rests` only when it names a valid rest
        // position within *this* item's own parameters.
        let mut rest = if let Some(index) = item_rest
            && let Some(Type::List(item_ty)) = params
                .get(index)
                .and_then(|param| self.ctx.krate.types.get(*param))
        {
            Some(RestParam {
                index,
                item_ty: *item_ty,
            })
        } else {
            None
        };
        // The resolved item has no rest slot of its own, so a name-keyed
        // rest is only credible when this call cannot be explained by the
        // item's fixed arity: a non-variadic function cannot absorb more
        // arguments than it has parameters. Without that condition a
        // same-named variadic export elsewhere (compat's `omit(object,
        // ...paths)`) is adopted for a fixed-arity callee whose matching
        // slot merely happens to be a list (`omit(obj, keys: K[])`), and
        // the array argument is packed into a spurious one-element list.
        if rest.is_none()
            && call.arguments.len() > params.len()
            && let Some(candidate) = self.functions.rest(name)
            && candidate.index < params.len()
            && matches!(
                params
                    .get(candidate.index)
                    .and_then(|param| self.ctx.krate.types.get(*param)),
                Some(Type::List(_))
            )
        {
            rest = Some(candidate);
        }
        rest
    }

    /// A rest slot adopted from the selected overload.
    ///
    /// Adopt a rest slot from the selected overload only when it names a
    /// valid rest position within *this* resolved item's own parameters.
    /// `selected_overload` is keyed by the bare callee name, so a
    /// same-named export in another module (compat's variadic
    /// `merge(object, ...sources)`) can be picked even when the explicit
    /// relative import resolved to a different, fixed-arity function
    /// (object's `merge(target, source)`). Without this guard the
    /// compat rest leaks in and packs the trailing positional argument
    /// into a spurious array. Mirrors the `function_rests` guard above:
    /// the concretely resolved item is the source of truth for whether a
    /// parameter slot is variadic. The same arity condition applies: a
    /// call the item's own fixed arity already accounts for needs no
    /// rest, so adopting one here can only mis-pack an argument.
    fn overload_rest_param(
        &self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee: &ItemCallee,
        selected_overload: Option<&OverloadSignature>,
    ) -> Option<RestParam> {
        let params = &callee.params;
        if call.arguments.len() > params.len()
            && let Some(signature) = selected_overload
            && let Some(index) = signature.rest
            && let Some(Type::List(item_ty)) = signature
                .params
                .get(index)
                .and_then(|param| self.ctx.krate.types.get(*param))
            && index < params.len()
            && matches!(
                params
                    .get(index)
                    .and_then(|param| self.ctx.krate.types.get(*param)),
                Some(Type::List(_))
            )
        {
            return Some(RestParam {
                index,
                item_ty: *item_ty,
            });
        }
        None
    }

    /// Note the arguments of `call` that `callee` holds as callbacks with an
    /// untyped parameter (`(value: any) => unknown`, `(...args: any[]) => any`).
    ///
    /// What such a callback is passed, and so what it answers, is only a claim:
    /// `flow(getProp, uniq)` calls `uniq` with whatever `getProp` answered. A
    /// generic function given for one stays at its own signature
    /// ([`Self::function_at`]), so the call's result is not read as the claim.
    fn note_open_callbacks(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee: &FunctionType,
    ) {
        let takes_open_record = self.ctx.closed_records.is_some()
            && call.arguments.iter().any(|argument| {
                let span = argument.span();
                self.checker_binding_type(span.start, span.end)
                    .is_some_and(|given| self.is_open_record(given))
            });
        let types = &self.ctx.krate.types;
        for (index, argument) in call.arguments.iter().enumerate() {
            let taken = callee
                .parameters()
                .argument(index, types)
                .map(|param| smelt_hir::type_normalize::peel_optional(types, param).0);
            if let Some(Type::Function(callback)) = taken.and_then(|param| types.get(param))
                && callback.parameters().takes_untyped(types)
                && let Some(value) = argument.as_expression()
            {
                let start = value.get_inner_expression().span().start;
                self.open_callback_arguments.insert(start);
                if takes_open_record {
                    self.open_record_callbacks.insert(start, callback.clone());
                }
            }
        }
    }

    /// Lower a call's arguments against the item's parameters by position.
    fn positional_item_arguments<'a>(
        &mut self,
        call: &'a oxc::ast::ast::CallExpression<'a>,
        callee: &ItemCallee,
        rest: Option<RestParam>,
        selected_overload: Option<&OverloadSignature>,
        (instantiated, checked): (Option<&OverloadSignature>, bool),
        body: &mut Body,
    ) -> Result<(Vec<smelt_hir::ExprId>, Vec<CallArg<'a>>), SmeltError> {
        let params = &callee.params;
        let callee_type_params = &callee.type_params;
        let fixed_param_count = rest.map_or(params.len(), |rest| rest.index);
        // A generic callee's declared parameter types still carry raw
        // `TypeParam`s, so handing one to a function *literal* argument
        // contextually types its parameters with a type variable that is
        // not in the closure's own scope — which lowers to `SmeltUnknown`
        // and then forces the concrete sibling arguments to be erased to
        // match. `mapArr(nums, x => x * 2)` with `nums: number[]` erased
        // the closure, re-erased an already concrete `SmeltList<f64>` to
        // call the instantiation, and un-erased the result: four erasure
        // sites from one missing annotation.
        //
        // The instantiation is recoverable from the *other* arguments,
        // and the machinery already exists below for the return type. So
        // function-literal arguments are lowered in a second pass, with
        // their hint substituted from the bindings the value arguments
        // imply.
        //
        // Only syntactic function literals, and lists of nothing else, are
        // deferred. Constructing one cannot observe or mutate state, so moving it after its
        // siblings preserves JavaScript's left-to-right argument
        // evaluation order; any other argument keeps its source position.
        let defer_literal_callbacks = params
            .iter()
            .any(|param| self.overload_constraint_contains_unresolved_type_param(*param));
        // Explicit type arguments (`keep<number>([], 9)`) fix the callee's
        // parameters exactly as TypeScript does: every argument is lowered
        // at the parameter they instantiate, so an empty `[]` is the
        // `number[]` the call passes, not a list of erased values.
        let explicit = self.explicit_call_type_bindings(callee_type_params, call);
        let hint_at = |builder: &mut Self, index: usize, arg: &Argument<'_>| {
            if let Some(param) = instantiated.and_then(|signature| signature.params.get(index)) {
                return Some(*param);
            }
            let implementation_hint = params.get(index).copied().map(|hint| {
                explicit.as_ref().map_or(hint, |explicit| {
                    builder.substitute_type_params(hint, explicit)
                })
            });
            if let Some(bound) = implementation_hint
                .and_then(|hint| builder.object_literal_bound_hint(hint, callee_type_params, arg))
            {
                return Some(bound);
            }
            // An object literal is never typed by a RECORD hint that names the
            // callee's own uninstantiated type parameters (`obj: Record<K,
            // V>`): they name nothing at the call site, so the literal would
            // become `Dict<K, V>` and inference would bind `K := K`, leaking the
            // raw parameters into the call's result. Its own shape decides, and
            // the parameters are inferred from it. A declared shape (`box:
            // Box<T>`, a generated struct) keeps its hint: the literal must be
            // built as that struct.
            if matches!(arg, Argument::ObjectExpression(_))
                && implementation_hint.is_some_and(|hint| {
                    matches!(builder.ctx.krate.types.get(hint), Some(Type::Dict(..)))
                        && builder.mentions_type_params(hint, callee_type_params)
                })
            {
                return None;
            }
            // A bare type parameter of the callee (`value: A`) names nothing
            // at the call site either: `["x"]` lowered at it would be typed
            // `A`, a type no caller declares, which leaks the callee's
            // parameter into the caller and erases the callee at every call.
            // The argument's own type binds it.
            if implementation_hint.is_some_and(|hint| {
                matches!(
                    builder.ctx.krate.types.get(hint),
                    Some(Type::TypeParam { name, .. })
                        if callee_type_params.iter().any(|param| param.name == *name)
                )
            }) {
                return None;
            }
            // The struct is the one the checker resolved the call at: `Box<T>`
            // is `Box<Person>`, also where `T` stands in a literal within it.
            if matches!(arg, Argument::ObjectExpression(_))
                && let Some(hint) = implementation_hint
                && builder.mentions_type_params(hint, callee_type_params)
            {
                let resolved = builder.checked_call_type_bindings(callee_type_params, call.span);
                // A function that calls itself with its own `T` in the type has
                // one body, whose `T` that is.
                if !resolved
                    .values()
                    .any(|ty| builder.mentions_type_params(*ty, callee_type_params))
                {
                    return Some(builder.substitute_type_params(hint, &resolved));
                }
            }
            if matches!(arg, Argument::RegExpLiteral(_)) {
                selected_overload
                    .and_then(|signature| signature.params.get(index).copied())
                    .or(implementation_hint)
            } else {
                implementation_hint
            }
        };
        // Spreads are expanded before the positional walk: a spread of
        // a tuple contributes one argument PER ELEMENT, so the mapping
        // from source arguments to parameters is only positional after
        // expansion. See `lowering::spread_arguments`. A list spread binds
        // the fixed parameters it covers to its elements, as for every other
        // fixed-arity callee.
        let expanded = self.expanded_call_arguments(&call.arguments, body)?;
        let expanded = if rest.is_none() {
            let fixed_params = params.get(..fixed_param_count).unwrap_or_default();
            self.distribute_trailing_list_spread(expanded, fixed_params, body)?
        } else {
            expanded
        };
        let fixed_arguments = expanded
            .iter()
            .copied()
            .take(fixed_param_count)
            .collect::<Vec<_>>();
        // Without a rest parameter the arguments past the fixed ones are
        // dropped, and still evaluated by the caller.
        let dropped = if rest.is_none() {
            expanded
                .get(fixed_param_count..)
                .unwrap_or_default()
                .to_vec()
        } else {
            Vec::new()
        };
        let mut lowered: Vec<Option<smelt_hir::ExprId>> = vec![None; fixed_arguments.len()];
        let mut deferred: Vec<usize> = Vec::new();
        for (index, arg) in fixed_arguments.iter().enumerate() {
            let CallArg::Source(source) = arg else {
                // An expanded spread element is already lowered, and it
                // is a tuple field read: never a literal callback, so it
                // cannot be deferred and needs no hint.
                lowered[index] = Some(self.lower_call_arg(*arg, None, body)?);
                continue;
            };
            if defer_literal_callbacks && source.as_expression().is_some_and(only_makes_functions) {
                deferred.push(index);
                continue;
            }
            let hint = hint_at(self, index, source);
            lowered[index] = Some(self.lower_call_arg(*arg, hint, body)?);
        }
        if !deferred.is_empty() {
            let substitutions =
                self.deferred_callback_bindings(call, (callee, checked), &lowered, body);
            for index in deferred {
                let arg = fixed_arguments[index];
                // Only a `Source` entry is ever deferred (the loop above
                // defers literal callbacks, which an expanded spread
                // element cannot be), so the hint still has source to
                // apply to.
                let CallArg::Source(source) = arg else {
                    lowered[index] = Some(self.lower_call_arg(arg, None, body)?);
                    continue;
                };
                let hint = hint_at(self, index, source).map(|hint| {
                    if substitutions.is_empty() {
                        hint
                    } else {
                        self.substitute_type_params(hint, &substitutions)
                    }
                });
                lowered[index] = Some(self.lower_call_arg(arg, hint, body)?);
            }
        }
        let mut args = lowered.into_iter().flatten().collect::<Vec<_>>();
        if let Some(rest) = rest {
            let parameters = ParameterList {
                types: params,
                rest: Some(rest.index),
            };
            let rest_args = call
                .arguments
                .iter()
                .enumerate()
                .skip(rest.index)
                .map(|(index, arg)| {
                    let source = CallArg::Source(arg);
                    match self.argument_slot(&source, parameters, index) {
                        Some(slot) => self.lower_call_arg(source, Some(slot), body),
                        None => self.argument(arg, body),
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            let rest_ty = self.ctx.krate.types.intern(Type::List(rest.item_ty));
            let span = self.span(call.span.start, call.span.end);
            // Omitted optional parameters before the rest list are `undefined`.
            Self::fill_omitted_arguments(&mut args, params.get(..rest.index), span, body);
            args.push(self.rest_argument_list(rest_args, rest_ty, span, body));
        }
        Ok((args, dropped))
    }

    /// Type bindings the already-lowered value arguments imply, for hinting the
    /// function literals deferred behind them.
    fn deferred_callback_bindings(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        (callee, checked): (&ItemCallee, bool),
        lowered: &[Option<smelt_hir::ExprId>],
        body: &Body,
    ) -> HashMap<smelt_hir::Symbol, smelt_hir::TypeId> {
        let params = &callee.params;
        let callee_type_params = &callee.type_params;
        let mut substitutions = HashMap::new();
        match self.explicit_call_type_bindings(callee_type_params, call) {
            Some(explicit) => substitutions = explicit,
            None => {
                for (index, lowered_arg) in lowered.iter().enumerate() {
                    let (Some(param), Some(lowered_arg)) =
                        (params.get(index).copied(), *lowered_arg)
                    else {
                        continue;
                    };
                    let arg_ty = Self::expr_ty(body, lowered_arg);
                    let _ = self.infer_overload_type(param, arg_ty, &mut substitutions);
                }
            }
        }
        // As for the call's result (`instantiated_call_return_at`): a body typed
        // at the checker's signature, or one that keeps its type parameters,
        // takes the checker's bindings for what its parameters name; another
        // only for what a passed argument holds.
        let keeps = checked || self.signature_keeps_its_type_params(params, callee.return_ty);
        let passed = call.arguments.len();
        self.bind_from_checker_result(
            callee_type_params,
            &|builder: &ModuleBuilder<'_>, name: smelt_hir::Symbol, bound| {
                params.iter().enumerate().any(|(index, param)| {
                    if keeps {
                        builder.mentions_type_param_named(*param, name)
                    } else {
                        index < passed
                            && builder.argument_left_open(bound)
                            && builder.type_param_in_value_position(*param, name)
                    }
                })
            },
            callee.return_ty,
            call,
            &mut substitutions,
        );
        let deferred = params
            .iter()
            .zip(lowered)
            .filter(|(_, argument)| argument.is_none())
            .map(|(param, _)| *param)
            .collect::<Vec<_>>();
        self.bind_deferred_from_instantiation(
            (callee_type_params, &deferred),
            call,
            &mut substitutions,
        );
        // A callback's `key: K` with `K extends keyof T` is a string, whatever
        // the value arguments left unbound. A parameter only a callback's
        // RETURN spells is the callback's to answer instead: `groupBy(xs, n =>
        // n % 2 ? "odd" : "even")` binds `K extends PropertyKey` to the
        // body's `string`, and pinning the hint to the constraint first would
        // retype that body at `string | number | symbol`, erasing the key
        // the callee is generic over.
        let open: Vec<smelt_hir::Symbol> = callee_type_params
            .iter()
            .map(|param| param.name)
            .filter(|name| {
                substitutions
                    .get(name)
                    .is_none_or(|bound| self.ctx.krate.types.get(*bound) == Some(&Type::Unknown))
            })
            .collect();
        self.bind_primitive_constraints(callee_type_params, &mut substitutions);
        for name in self.callback_answered_type_params(params) {
            if open.contains(&name) {
                substitutions.remove(&name);
            }
        }
        substitutions
    }

    /// The type parameters a call's callbacks answer: each occurs in the
    /// return of a function-typed parameter and nowhere a value flows IN (a
    /// callback's own parameters, or any other parameter).
    fn callback_answered_type_params(
        &self,
        params: &[smelt_hir::TypeId],
    ) -> Vec<smelt_hir::Symbol> {
        let mut returned = Vec::new();
        let mut supplied = Vec::new();
        for param in params {
            match self.ctx.krate.types.get(*param) {
                Some(Type::Function(function)) => {
                    self.collect_type_params(function.return_ty, &mut returned);
                    for input in &function.params {
                        self.collect_type_params(*input, &mut supplied);
                    }
                }
                _ => self.collect_type_params(*param, &mut supplied),
            }
        }
        returned.retain(|name| !supplied.contains(name));
        returned
    }

    /// The type of a call of the implementation `callee` whose overload claims
    /// `claim`: the claim, unless the body is known to return something else.
    /// An overload is never checked against the body it is written over, and a
    /// value converted to a claim it breaks is invented (`undefined` read as
    /// the number `0`). The implementation's own return, at this call's
    /// arguments, stands where
    ///
    /// - it can be absent and the claim cannot (`T | undefined` behind `T`);
    /// - no argument binds the type parameter it returns (the `U` of
    ///   `reduce<T, U>(xs: T[], f, initial?: U): U` without `initial`);
    /// - it is a callable taking any arguments, and the claim fixes their
    ///   number and says nothing else about them.
    fn claim_the_body_keeps(
        &mut self,
        callee: &ItemCallee,
        claim: smelt_hir::TypeId,
        args: &[smelt_hir::ExprId],
        span: oxc::span::Span,
        body: &Body,
    ) -> smelt_hir::TypeId {
        let returned = callee.return_ty;
        if returned == claim {
            return claim;
        }
        let mut bindings = HashMap::new();
        for (param, arg) in callee.params.iter().zip(args) {
            let arg_ty = Self::expr_ty(body, *arg);
            let _ =
                self.infer_callee_type_bindings(&callee.type_params, *param, arg_ty, &mut bindings);
        }
        self.bind_from_asserted_return(&callee.type_params, returned, span, &mut bindings);
        if self.lowered_return_admits_absence(returned, claim) {
            let _ = self.infer_overload_type(returned, claim, &mut bindings);
        } else if !self.claims_only_an_arity(returned, claim)
            && self
                .return_leaf_type_param(returned)
                .is_none_or(|name| bindings.contains_key(&name))
        {
            return claim;
        }
        self.complete_callee_type_substitution(&callee.type_params, &mut bindings);
        self.substitute_type_params(returned, &bindings)
    }

    /// Call a name that is not a function item: an import, or a const holding a
    /// callable, whose value is read and called.
    fn non_function_item_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_ident: &oxc::ast::ast::IdentifierReference<'_>,
        item: smelt_hir::ItemId,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let item_ty = self
            .item_expr_type(
                item,
                self.span(callee_ident.span.start, callee_ident.span.end),
            )
            // not a new erasure: a non-function falls through to the
            // recorded `ByName` site below
            .unwrap_or_else(|_| self.unknown_type(NotNewErasure::ErasedUpstream));
        // A module slot's item has no value type of its own; its binding does.
        let item_ty = self
            .mutable_global_type(item)
            .or_else(|| self.module_globals.get(callee_ident.name.as_str()).copied())
            .filter(|ty| matches!(self.ctx.krate.types.get(*ty), Some(Type::Function(_))))
            .unwrap_or(item_ty);
        if let Some(Type::Function(function)) = self.ctx.krate.types.get(item_ty).cloned() {
            // Read the item's VALUE as the callee. `identifier_expression`
            // is the general "read this name" path and inlines a
            // module const's initializer, so it produces the real
            // callable for a const aliasing a function, an arrow, or
            // a builtin global.
            let callee = self.identifier_expression(
                callee_ident.name.as_str(),
                callee_ident.span.start,
                callee_ident.span.end,
                body,
            )?;
            let args = call
                .arguments
                .iter()
                .map(|arg| self.argument(arg, body))
                .collect::<Result<Vec<_>, _>>()?;
            let spread_positions = call
                .arguments
                .iter()
                .map(Argument::is_spread)
                .collect::<Vec<_>>();
            let span = self.span(call.span.start, call.span.end);
            let args =
                self.pack_value_call_arguments(&function, args, &spread_positions, span, body)?;
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall { callee, args },
                ty: function.return_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        // A callable with no static signature is still called: JavaScript reads
        // the binding and invokes whatever it holds at run time.
        let callee = self.identifier_expression(
            callee_ident.name.as_str(),
            callee_ident.span.start,
            callee_ident.span.end,
            body,
        )?;
        self.erased_value_call(callee, callee_ident.span, call, body)
    }
}

/// Whether evaluating `expression` makes functions, and besides them only the
/// lists and the objects that hold them and constants: a function literal,
/// `[(n) => n > 1, (n) => n < 9]`, `{ name: "size", read: (box) => box.size }`.
/// Nothing the program does can tell when it is evaluated.
fn only_makes_functions(expression: &Expression<'_>) -> bool {
    let mut makes_one = false;
    makes_only_constants(expression, &mut makes_one) && makes_one
}

/// Whether evaluating `expression` runs nothing and reads nothing. Sets
/// `makes_function` where it makes a function.
fn makes_only_constants(expression: &Expression<'_>, makes_function: &mut bool) -> bool {
    match expression.get_inner_expression() {
        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
            *makes_function = true;
            true
        }
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::Identifier(name) => name.name == "undefined",
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
            element
                .as_expression()
                .is_some_and(|item| makes_only_constants(item, makes_function))
        }),
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    !property.computed && makes_only_constants(&property.value, makes_function)
                }
                ObjectPropertyKind::SpreadProperty(_) => false,
            })
        }
        _ => false,
    }
}
