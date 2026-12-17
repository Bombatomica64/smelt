//! Direct calls of a named function: `f(..)` where `f` resolves to a module item.
//!
//! The decision runs in stages: resolve the item, pick its rest slot and overload,
//! lower the arguments, then settle the return type the call site sees.

use crate::lowering::erasure::NotNewErasure;
use crate::lowering::spread_arguments::CallArg;
use crate::lowering::{ModuleBuilder, RestParam};
use crate::{OverloadSignature, SmeltError};
use oxc::ast::ast::Argument;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, FunctionType, Item, Literal, Type, TypeParamDef,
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
        if smelt_stdlib::is_error_class_name(callee_ident.name.as_str()) {
            return self.error_function_call(call, body);
        }
        if self.scope.is_bound(callee_ident.name.as_str()) {
            return self.bound_local_call(call, callee_ident, body);
        }
        let Some(item) = self.items.get(callee_ident.name.as_str()).copied() else {
            return self.unresolved_callee_call(call, callee_ident, body);
        };
        let Item::Function(function) = self.item_ref(item) else {
            return self.non_function_item_call(call, callee_ident, item, body);
        };
        let callee = ItemCallee {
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
        };
        self.function_item_call(call, callee_ident, &callee, body)
    }

    /// Call a resolved function item: pick its rest slot and overload, lower the
    /// arguments, then settle the return type the call site sees.
    fn function_item_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_ident: &oxc::ast::ast::IdentifierReference<'_>,
        callee: &ItemCallee,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let name = callee_ident.name.as_str();
        let mut rest = self.declared_rest_param(call, name, callee);
        if let Some((item, signature)) = self.proto_instantiation(call, name, callee) {
            return self.overload_body_call(call, callee_ident, item, &signature, body);
        }
        let selected_overload = self.item_call_overload(call, name, callee, body)?;
        if let Some(signature) = &selected_overload
            && let Some(overload_body) = signature.body
            && !Self::call_has_spread_arguments(call)
            && !self.call_suppresses_type_errors(call)
        {
            return self.overload_body_call(call, callee_ident, overload_body, signature, body);
        }
        if rest.is_none() {
            rest = self.overload_rest_param(call, callee, selected_overload.as_ref());
        }
        let return_ty = selected_overload
            .as_ref()
            .map_or(callee.return_ty, |signature| signature.return_ty);
        let return_ty = self.representable_overload_return_ty(callee.return_ty, return_ty);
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
        let fixed_param_count = rest.map_or(callee.params.len(), |rest| rest.index);
        if rest.is_none() && call.arguments.len() > fixed_param_count {
            for arg in call.arguments.iter().skip(fixed_param_count) {
                let _ = self.argument(arg, body)?;
            }
        }
        let function_ty = FunctionType {
            params: callee.params.clone(),
            rest: rest.map(|rest| rest.index),
            required_params: callee.required_params,
            mutable_params: Vec::new(),
            return_ty: callee.return_ty,
            is_async: callee.is_async,
            may_throw: false,
        };
        let args = if rest.is_some() && call.arguments.iter().any(Argument::is_spread) {
            self.spread_closure_call_arguments(&function_ty, rest, call, body)?
        } else {
            self.positional_item_arguments(call, callee, rest, selected_overload.as_ref(), body)?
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
        } else if selected_overload.is_none() {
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
                None => self.instantiated_call_return(
                    &callee.type_params,
                    &callee.params,
                    &args,
                    return_ty,
                    call,
                    body,
                )?,
            }
        } else {
            return_ty
        };
        let return_ty = self.unbound_overload_return_ty(callee, return_ty, &args, call.span, body);
        // An overload's return may fall back to the implementation's, which
        // can spell the parts of a callable view; no call binds those.
        let return_ty = self.view_parts_at_bound(&callee.type_params, return_ty);
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(callee.item),
            ty: self.ctx.krate.types.intern(Type::Function(function_ty)),
            span: self.span(callee_ident.span.start, callee_ident.span.end),
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty: return_ty,
            span: self.span(call.span.start, call.span.end),
        }))
    }

    /// PROTOTYPE: the body lowered for this call's resolved signature.
    fn proto_instantiation(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        name: &str,
        callee: &ItemCallee,
    ) -> Option<(smelt_hir::ItemId, OverloadSignature)> {
        let pass = crate::proto::with(|state| state.pass)?;
        self.functions.overloads(name).filter(|o| !o.is_empty())?;
        let (file, symbol) = match self.item_ref(callee.item) {
            Item::Function(function) => (function.span.file.0, function.name),
            _ => return None,
        };
        let records = self.ctx.krate.erasures.len();
        let resolved = self.proto_signature(call, name);
        self.ctx.krate.erasures.truncate(records);
        let decl = crate::proto::decl(file, symbol);
        let line = |outcome: &str| format!("CALL\t{}\t{}\t{name}\t{outcome}", call.span.start, decl.0);
        let sig = match resolved {
            Ok(sig) => sig,
            Err(reason) => { crate::proto::with(|state| state.log.push(line(&reason))); return None; }
        };
        crate::proto::with(|state| {
            let wanted = state.requests.entry(decl).or_default();
            if !wanted.contains(&sig) { wanted.push(sig.clone()); }
        });
        if pass < 2 { return None; }
        let found = crate::proto::with(|state| state.bodies.get(&(decl, sig.clone())).cloned()).flatten();
        crate::proto::with(|state| state.log.push(line(&match &found {
            Some(Ok(_)) => "typed".to_owned(),
            Some(Err(reason)) => reason.clone(),
            None => "not requested in time".to_owned(),
        })));
        let item = found?.ok()?;
        let count = sig.0.len();
        Some((item, OverloadSignature {
            type_params: Vec::new(), params: sig.0, param_lengths: vec![None; count], rest: None, min_rest: 0,
            required_params: None, return_ty: sig.1, deferred_return: None, is_async: false,
            param_names: vec![None; count], body: Some(item),
        }))
    }

    /// PROTOTYPE: the resolved signature of `call` at its argument count, in HIR types.
    ///
    /// The declared overload with its type parameters bound once, from every
    /// position of the checker's instantiation that HIR can spell.
    fn proto_signature(&mut self, call: &oxc::ast::ast::CallExpression<'_>, name: &str) -> Result<crate::proto::Sig, String> {
        use smelt_ts_model::TsTypeKind;
        if Self::call_has_spread_arguments(call) { return Err("spread argument".to_owned()); }
        if self.call_suppresses_type_errors(call) { return Err("suppressed type error".to_owned()); }
        let facts = self.ts_facts.ok_or("no facts")?;
        let (start, end) = (call.span.start, call.span.end);
        let (signature, index) = facts.call_signatures.get(self.path.as_str()).and_then(|f| f.get(&(start, end))).ok_or("no resolved signature")?;
        let declared = self.functions.overloads(name).and_then(|o| o.get(*index)).cloned().ok_or("overload index")?;
        let mut pairs = Vec::new();
        let last = signature.parameters.len().saturating_sub(1);
        for index in 0..call.arguments.len() {
            let ty = if signature.has_rest && index >= last {
                let rest = signature.parameters[last].ty;
                match facts.types.get(rest).map(|ty| &ty.kind) {
                    Some(TsTypeKind::Array { element, .. }) => *element,
                    Some(TsTypeKind::Tuple { elements, .. }) => elements.get(index - last).or(elements.last()).ok_or("rest tuple")?.ty,
                    _ => return Err("rest shape".to_owned()),
                }
            } else {
                signature.parameters.get(index).ok_or("extra argument")?.ty
            };
            let slot = match declared.rest {
                Some(rest) if index >= rest => declared.params.get(rest).and_then(|ty| match self.ctx.krate.types.get(*ty) {
                    Some(Type::List(item)) => Some(*item),
                    Some(Type::Tuple(items)) => items.get(index - rest).copied(),
                    _ => None,
                }),
                _ => declared.params.get(index).copied(),
            };
            pairs.push((slot.ok_or("declared parameter")?, ty));
        }
        let at = facts.type_id_at(&self.path, start, end).ok_or("no call type")?;
        pairs.push((declared.return_ty, at));
        let mut bindings = HashMap::new();
        let mut spelled = Vec::new();
        for (slot, ty) in &pairs {
            let found = if self.mentions_type_params(*slot, &declared.type_params) || self.type_mentions_unknown(*slot) {
                self.proto_type(*ty, start, end, "")
            } else { Ok(*slot) };
            // A list parameter given a tuple: its element is the union of the tuple's.
            let found = found.map(|found| match (self.ctx.krate.types.get(*slot), self.ctx.krate.types.get(found).cloned()) {
                (Some(Type::List(_)), Some(Type::Tuple(mut items))) if !items.is_empty() => {
                    let mut seen = Vec::new();
                    items.retain(|item| !seen.contains(item) && { seen.push(*item); true });
                    let item = if let [only] = items.as_slice() { *only } else { self.ctx.krate.types.intern(Type::Union(items)) };
                    self.ctx.krate.types.intern(Type::List(item))
                }
                _ => found,
            });
            if let Ok(found) = found { self.collect_instance_bindings(*slot, found, &mut bindings); }
            spelled.push(found);
        }
        let mut types = Vec::new();
        let count = pairs.len();
        for (index, ((slot, _), spelled)) in pairs.iter().zip(spelled).enumerate() {
            let what = if index + 1 == count { "return" } else { "param" };
            let substituted = self.substitute_type_params(*slot, &bindings);
            let closed = !self.type_mentions_unknown(substituted) && !self.mentions_type_params(substituted, &declared.type_params);
            types.push(if closed { substituted } else { spelled.map_err(|e| format!("{what}{e}"))? });
        }
        let result = types.pop().ok_or("no return")?;
        if matches!(self.ctx.krate.types.get(result), Some(Type::Never)) { return Err("return is never".to_owned()); }
        // No adapter converts a list at `return` into a union of tuple shapes.
        if let Some(Type::Union(arms)) = self.ctx.krate.types.get(result)
            && arms.iter().any(|arm| matches!(self.ctx.krate.types.get(*arm), Some(Type::Tuple(_)))) {
            return Err("return is a union of tuples".to_owned());
        }
        Ok((types, result))
    }

    /// PROTOTYPE: a checker type as HIR, refusing an erased one.
    fn proto_type(&mut self, id: smelt_ts_model::TsTypeId, start: u32, end: u32, what: &str) -> Result<smelt_hir::TypeId, String> {
        let facts = self.ts_facts.ok_or("no facts")?;
        let kind = facts.types.get(id).map(|ty| format!("{:?}", ty.kind)).unwrap_or_default();
        let kind = kind.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_owned();
        let ty = self.proto_respell(facts, id, start, end).ok_or_else(|| format!("{what} not expressible: {kind}"))?;
        if self.type_mentions_unknown(ty) { return Err(format!("{what} holds unknown")); }
        if std::env::var_os("SMELT_PROTO_WIDEN").is_some()
            && let Some(Type::Tuple(items)) = self.ctx.krate.types.get(ty).cloned()
                        && let Some(first) = items.first().copied()
            && items.iter().all(|item| *item == first)
        {
            return Ok(self.ctx.krate.types.intern(Type::List(first)));
        }
        Ok(ty)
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
                    .map(|argument| oxc::span::GetSpan::span(argument).start),
            )
            .any(|start| self.has_ts_error_suppression_before(start))
    }

    /// Call the body of the overload `signature` selects (`overload_body`, see
    /// `decls/overload_bodies.rs`): the arguments are lowered against the
    /// overload's own parameters, by position, and the call is typed as the
    /// selected overload's return, instantiated for this call.
    fn overload_body_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee_ident: &oxc::ast::ast::IdentifierReference<'_>,
        overload_body: smelt_hir::ItemId,
        signature: &OverloadSignature,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Item::Function(function) = self.item_ref(overload_body) else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "an overload body is a function item",
            ));
        };
        let callee = ItemCallee {
            item: overload_body,
            params: function.params.iter().map(|param| param.ty).collect(),
            rest: function.rest,
            required_params: function.required_params,
            return_ty: function.return_ty,
            is_async: function.is_async,
            type_params: self.callee_own_type_params(overload_body),
        };
        let signature = &self.overload_instance_at_checker(&callee, signature.clone(), call);
        let args = self.positional_item_arguments(call, &callee, None, Some(signature), body)?;
        let signature =
            &self.overload_instance_at_arguments(&callee, signature.clone(), &args, body);
        let return_ty = self.view_parts_at_bound(&callee.type_params, signature.return_ty);
        let function_ty = FunctionType {
            params: callee.params.clone(),
            rest: callee.rest,
            required_params: callee.required_params,
            mutable_params: Vec::new(),
            return_ty: callee.return_ty,
            is_async: callee.is_async,
            may_throw: false,
        };
        let callee_expr = body.push_expr(Expr {
            kind: ExprKind::Item(overload_body),
            ty: self.ctx.krate.types.intern(Type::Function(function_ty)),
            span: self.span(callee_ident.span.start, callee_ident.span.end),
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::Call {
                callee: callee_expr,
                args,
            },
            ty: return_ty,
            span: self.span(call.span.start, call.span.end),
        }))
    }

    /// `instance`, the overload a call of its body `callee` selected, with the
    /// type parameters overload selection left without evidence bound as the
    /// checker resolved this very call.
    ///
    /// Selection asks which signature accepts the arguments and binds only
    /// what their values supply. A data-last call (`dropWhile((x: number) => x
    /// < 2)`) supplies no value of `T`: only the callback's parameter and the
    /// call's context name it, and TypeScript's inference reads both. The
    /// callee is a Rust generic in `T`, so binding it is picking the
    /// instantiation the source picked; the erased implementation has no such
    /// parameter, and its calls keep what it returns.
    ///
    /// Only a binding free of `unknown` is taken: an erased part of the
    /// checker's answer adds nothing to the one selection made.
    fn overload_instance_at_checker(
        &mut self,
        callee: &ItemCallee,
        instance: OverloadSignature,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> OverloadSignature {
        if self.open_instance_params(callee, &instance).is_empty() {
            return instance;
        }
        let records = self.ctx.krate.erasures.len();
        let resolved = self.checker_call_type(call.span.start, call.span.end);
        // The checker's answer is evidence here, not a type the program
        // keeps: what lowering it recorded erased is not in the program.
        self.ctx.krate.erasures.truncate(records);
        let Some(resolved) = resolved else {
            return instance;
        };
        let mut from_checker = HashMap::new();
        if !self.infer_callee_type_bindings(
            &callee.type_params,
            callee.return_ty,
            resolved,
            &mut from_checker,
        ) {
            return instance;
        }
        self.overload_instance_rebound(callee, instance, &from_checker)
    }

    /// `instance` with the type parameters still open once its arguments were
    /// lowered bound by the callbacks among them.
    ///
    /// The checker can leave one open that the program supplies: in
    /// `reduce((sum, item: number) => sum + item, 0)` only the annotation of a
    /// callback parameter names `T`. The lowered callback declares that type,
    /// and it is what Rust infers the generic from.
    fn overload_instance_at_arguments(
        &mut self,
        callee: &ItemCallee,
        instance: OverloadSignature,
        args: &[smelt_hir::ExprId],
        body: &Body,
    ) -> OverloadSignature {
        if self.open_instance_params(callee, &instance).is_empty() {
            return instance;
        }
        let mut from_arguments = HashMap::new();
        for (param, arg) in callee.params.iter().zip(args) {
            if let (Some(Type::Function(slot)), Some(Type::Function(callback))) = (
                self.ctx.krate.types.get(*param),
                self.ctx.krate.types.get(Self::expr_ty(body, *arg)),
            ) {
                // A callback may declare fewer parameters than it is passed.
                for (declared, actual) in slot.params.iter().zip(&callback.params) {
                    self.collect_instance_bindings(*declared, *actual, &mut from_arguments);
                }
            }
        }
        self.overload_instance_rebound(callee, instance, &from_arguments)
    }

    /// The type parameters of `callee` that `instance` leaves unbound, or
    /// bound to a type with an erased part.
    fn open_instance_params(
        &self,
        callee: &ItemCallee,
        instance: &OverloadSignature,
    ) -> Vec<smelt_hir::Symbol> {
        let bindings = self.overload_instance_bindings(callee, instance);
        callee
            .type_params
            .iter()
            .map(|param| param.name)
            .filter(|name| {
                bindings
                    .get(name)
                    .is_none_or(|bound| !self.binds_callee_param(*bound, callee))
            })
            .collect()
    }

    /// Whether `bound` is an instantiation of one of `callee`'s type
    /// parameters: free of erased parts and of those parameters themselves.
    fn binds_callee_param(&self, bound: smelt_hir::TypeId, callee: &ItemCallee) -> bool {
        !self.type_mentions_unknown(bound) && !self.mentions_type_params(bound, &callee.type_params)
    }

    /// `instance` with its open type parameters bound by `evidence`, where
    /// that names a type for them.
    fn overload_instance_rebound(
        &mut self,
        callee: &ItemCallee,
        instance: OverloadSignature,
        evidence: &HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> OverloadSignature {
        let mut bindings = self.overload_instance_bindings(callee, &instance);
        let found = self
            .open_instance_params(callee, &instance)
            .into_iter()
            .filter_map(|name| Some((name, *evidence.get(&name)?)))
            .filter(|(_, bound)| self.binds_callee_param(*bound, callee))
            .collect::<Vec<_>>();
        if found.is_empty() {
            return instance;
        }
        bindings.extend(found);
        OverloadSignature {
            params: callee
                .params
                .iter()
                .map(|param| self.substitute_type_params(*param, &bindings))
                .collect(),
            return_ty: self.substitute_type_params(callee.return_ty, &bindings),
            ..instance
        }
    }

    /// What `instance`, an instantiation of `callee`'s signature, binds each
    /// of the callee's type parameters to.
    fn overload_instance_bindings(
        &self,
        callee: &ItemCallee,
        instance: &OverloadSignature,
    ) -> HashMap<smelt_hir::Symbol, smelt_hir::TypeId> {
        let mut bindings = HashMap::new();
        let signature = callee
            .params
            .iter()
            .chain(std::iter::once(&callee.return_ty));
        let instantiated = instance
            .params
            .iter()
            .chain(std::iter::once(&instance.return_ty));
        for (declared, actual) in signature.zip(instantiated) {
            self.collect_instance_bindings(*declared, *actual, &mut bindings);
        }
        bindings
    }

    /// Record the type each type parameter of `declared` stands for in
    /// `actual`, the same type with its parameters substituted.
    fn collect_instance_bindings(
        &self,
        declared: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
        bindings: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        let (Some(declared_ty), Some(actual_ty)) = (
            self.ctx.krate.types.get(declared),
            self.ctx.krate.types.get(actual),
        ) else {
            return;
        };
        if let Type::TypeParam { name } = declared_ty {
            bindings.entry(*name).or_insert(actual);
            return;
        }
        for (declared_part, actual_part) in declared_ty.children().zip(actual_ty.children()) {
            self.collect_instance_bindings(declared_part, actual_part, bindings);
        }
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

    /// The overload a call of this item selects, if any.
    fn item_call_overload(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        name: &str,
        callee: &ItemCallee,
        body: &mut Body,
    ) -> Result<Option<OverloadSignature>, SmeltError> {
        match self.selected_overload_signature(name, &call.arguments, call.span, body) {
            Ok(selected) => Ok(selected),
            // A sibling in the same library may call the *implementation*
            // signature directly (e.g. es-toolkit's `sortedLastIndexBy`
            // passing the private `retHighest` flag that no public
            // overload declares). When the implementation's own arity
            // accepts the call, lower against the implementation types
            // instead of aborting on the overload table.
            Err(error) => {
                let required = callee.required_params.unwrap_or(callee.params.len());
                let arity_fits = call.arguments.len() >= required
                    && (callee.rest.is_some() || call.arguments.len() <= callee.params.len());
                if arity_fits { Ok(None) } else { Err(error) }
            }
        }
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

    /// Lower a call's arguments against the item's parameters by position.
    fn positional_item_arguments(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee: &ItemCallee,
        rest: Option<RestParam>,
        selected_overload: Option<&OverloadSignature>,
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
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
        // Only syntactic function literals are deferred. Constructing a
        // closure cannot observe or mutate state, so moving it after its
        // siblings preserves JavaScript's left-to-right argument
        // evaluation order; any other argument keeps its source position.
        let defer_literal_callbacks = params
            .iter()
            .any(|param| self.overload_constraint_contains_unresolved_type_param(*param));
        let hint_at = |builder: &mut Self, index: usize, arg: &Argument<'_>| {
            let implementation_hint = params.get(index).copied();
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
        // expansion. See `lowering::spread_arguments`.
        let expanded = self.expanded_call_arguments(&call.arguments, body)?;
        let fixed_arguments = expanded
            .iter()
            .copied()
            .take(fixed_param_count)
            .collect::<Vec<_>>();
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
            if defer_literal_callbacks
                && matches!(
                    source,
                    Argument::ArrowFunctionExpression(_) | Argument::FunctionExpression(_)
                )
            {
                deferred.push(index);
                continue;
            }
            let hint = hint_at(self, index, source);
            lowered[index] = Some(self.lower_call_arg(*arg, hint, body)?);
        }
        if !deferred.is_empty() {
            let mut substitutions = self.deferred_callback_bindings(call, callee, &lowered, body);
            // A call of an overload's own body knows its whole instantiation,
            // a data-last callback's parameters included.
            if let Some(instance) = selected_overload
                && instance.body == Some(callee.item)
            {
                let instantiated = self.overload_instance_bindings(callee, instance);
                for param in &callee.type_params {
                    if let Some(bound) = instantiated.get(&param.name)
                        && self.binds_callee_param(*bound, callee)
                    {
                        substitutions.entry(param.name).or_insert(*bound);
                    }
                }
            }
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
            let rest_args = call
                .arguments
                .iter()
                .skip(rest.index)
                .map(|arg| self.argument(arg, body))
                .collect::<Result<Vec<_>, _>>()?;
            let rest_ty = self.ctx.krate.types.intern(Type::List(rest.item_ty));
            args.push(body.push_expr(Expr {
                kind: ExprKind::ListLit(rest_args),
                ty: rest_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        Ok(args)
    }

    /// Type bindings the already-lowered value arguments imply, for hinting the
    /// function literals deferred behind them.
    fn deferred_callback_bindings(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        callee: &ItemCallee,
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

    /// The return of a call whose overload promises a concrete type over an
    /// implementation type parameter.
    ///
    /// An overload may promise a concrete return where the
    /// IMPLEMENTATION returns a type parameter no argument bound.
    /// es-toolkit `reduceAsync` is the shape: the implementation is
    /// `<T, U>(array, reducer, initialValue?: U): Promise<U>`, and a
    /// two-argument call supplies nothing that fixes `U` (the erased
    /// `vi.fn` reducer included), so the lowered body hands back a
    /// runtime-tagged value -- for an empty array, `undefined`.
    /// Asserting the overload's `Promise<number>` over that makes the
    /// emitter insert a JS `ToNumber` whose nullish arm MANUFACTURES a
    /// value (`undefined` becomes `f64::NAN`) and then fold
    /// `result === undefined` to `false`: the assertion the source
    /// wrote can never hold. The unbound parameter is the evidence that
    /// the concrete claim has no basis, so the erased return wins --
    /// the same reasoning as `renders_as_erased_function` above.
    fn unbound_overload_return_ty(
        &mut self,
        callee: &ItemCallee,
        return_ty: smelt_hir::TypeId,
        args: &[smelt_hir::ExprId],
        span: oxc::span::Span,
        body: &Body,
    ) -> smelt_hir::TypeId {
        let params = &callee.params;
        let callee_type_params = &callee.type_params;
        let implementation_return_ty = callee.return_ty;
        match self.return_leaf_type_param(implementation_return_ty) {
            Some(name) if return_ty != implementation_return_ty => {
                let mut substitutions = HashMap::new();
                for (param, arg) in params.iter().zip(args) {
                    let arg_ty = Self::expr_ty(body, *arg);
                    let _ = self.infer_callee_type_bindings(
                        callee_type_params,
                        *param,
                        arg_ty,
                        &mut substitutions,
                    );
                }
                // An assertion around the call is evidence too, as for
                // the single-signature instantiation above.
                self.bind_from_asserted_return(
                    callee_type_params,
                    implementation_return_ty,
                    span,
                    &mut substitutions,
                );
                if substitutions.contains_key(&name) {
                    return_ty
                } else {
                    // Still instantiate the implementation's unbound
                    // parameters (this one included) to `unknown`, so the
                    // erased return never leaks a raw callee `TypeParam`.
                    self.complete_callee_type_substitution(callee_type_params, &mut substitutions);
                    self.substitute_type_params(implementation_return_ty, &substitutions)
                }
            }
            _ => return_ty,
        }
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
            .module_globals
            .get(callee_ident.name.as_str())
            .copied()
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
                self.pack_value_call_arguments(&function, args, &spread_positions, span, body);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall { callee, args },
                ty: function.return_ty,
                span: self.span(call.span.start, call.span.end),
            }));
        }
        if self.imports.is_value(callee_ident.name.as_str()) {
            for arg in &call.arguments {
                let _ = self.argument(arg, body)?;
            }
            let ty = self.erase(ErasureReason::UntypedPackage);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty,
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
        let args = call
            .arguments
            .iter()
            .map(|arg| self.argument(arg, body))
            .collect::<Result<Vec<_>, _>>()?;
        let ty = self.erase(ErasureReason::ByName);
        Ok(body.push_expr(Expr {
            kind: ExprKind::ClosureCall { callee, args },
            ty,
            span: self.span(call.span.start, call.span.end),
        }))
    }
}
