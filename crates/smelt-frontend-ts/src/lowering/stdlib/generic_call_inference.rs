//! Generic call inference: binding a callee's type parameters from its argument
//! types and instantiating the declared return with those bindings.

use crate::SmeltError;
use crate::lowering::{ModuleBuilder, erasure::NotNewErasure};
use smelt_hir::{Body, FunctionType, Type, TypeParamDef};
use std::collections::HashMap;

/// Whether the checker's result of a call may bind a callee's type parameter
/// (by name), given what the arguments bound it to (`None`: nothing).
pub(in crate::lowering) type Bindable<'a> =
    &'a dyn Fn(&ModuleBuilder<'_>, smelt_hir::Symbol, Option<smelt_hir::TypeId>) -> bool;

impl ModuleBuilder<'_> {
    /// The declared result `return_ty` of a generic method whose parameters
    /// the receiver's type does not say, at one call.
    ///
    /// With no parameters to read arguments against, each of the method's own
    /// `type_params` is `unknown`: the declared return as it is would leak a
    /// `T` of the method into the caller, aliasing a parameter of that name
    /// there. A method whose parameters are known is typed as a function is
    /// ([`Self::instantiated_call_return`]).
    ///
    /// `return_ty` may also mention the enclosing class's parameters, which
    /// `resolve_method` substituted from the receiver or left as the caller's
    /// own; those are never bound here.
    ///
    /// Returns `return_ty` unchanged for a non-generic method, and keeps the
    /// declared return where instantiation would turn it into a function that
    /// renders as the erased `SmeltErasedFunction` (same rule as free calls).
    pub(in crate::lowering) fn instantiate_generic_method_result(
        &mut self,
        type_params: &[TypeParamDef],
        return_ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        if type_params.is_empty()
            || !self.overload_constraint_contains_unresolved_type_param(return_ty)
        {
            return return_ty;
        }
        let mut substitutions = HashMap::new();
        self.complete_callee_type_substitution(type_params, &mut substitutions);
        let substituted = self.substitute_type_params(return_ty, &substitutions);
        if self.renders_as_erased_function(substituted) {
            self.argument_lists_at_bound(type_params, return_ty)
        } else {
            substituted
        }
    }

    /// The result type of calling a generic function ITEM through its value
    /// (`(flatten as any)(array, depth)`), instantiated for these arguments.
    ///
    /// The value's type is the item's declared signature, spelled with the
    /// item's own type parameters; those are in scope only inside the item,
    /// so the result is instantiated as a direct call's is
    /// (`call_expression_lowering`'s item arm): bound from the arguments,
    /// then from a type assertion around the call
    /// (`bind_from_asserted_return`), and a parameter neither binds becomes
    /// `unknown`, the type the emitted definition yields for it. Without this
    /// the caller would hold a value of the callee's `T[]`, a type that names
    /// nothing at the call site.
    pub(in crate::lowering) fn instantiated_item_value_call_result(
        &mut self,
        item: smelt_hir::ItemId,
        function: &FunctionType,
        args: &[smelt_hir::ExprId],
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &Body,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let type_params = self.callee_own_type_params(item);
        self.instantiated_call_return(
            &type_params,
            &function.params,
            args,
            function.return_ty,
            call,
            body,
        )
    }

    /// The result type of one call of a generic callee: `return_ty` with the
    /// callee's own type parameters instantiated for this call.
    ///
    /// A direct call and a call through the item's value share this rule,
    /// because the instantiation does not depend on how the callee was named:
    ///
    /// 1. TypeScript's inference applies, approximated from the lowered
    ///    arguments ([`Self::infer_call_type_bindings`]): every position is a
    ///    candidate, read off the checker's answer where it has one;
    /// 2. an explicit type argument wider than that replaces it. A narrower one
    ///    does not: Rust binds the callee from its arguments alone, so the
    ///    arguments decide what the emitted call returns;
    /// 3. a type assertion around the call may bind what the arguments left
    ///    unbound;
    /// 4. a parameter nothing bound instantiates to `unknown`, the type the
    ///    emitted definition returns for it, so the result never carries a raw
    ///    callee `TypeParam` that would alias a same-named caller parameter;
    /// 5. the checker resolved the very same call, so the result may not
    ///    promise more than it did ([`Self::widened_call_type`]).
    ///
    /// A returned function with erased-unknown-rest parameters
    /// (`(...args: unknown[]) => T`, e.g. `constant`) lowers to the
    /// fully-erased `SmeltErasedFunction`, whose calls yield `unknown`
    /// regardless of the declared payload. Concretizing its return from the
    /// argument types would desync the value's runtime shape from the concrete
    /// type its call sites would then expect, so such a curried generic keeps
    /// its declared erased signature.
    pub(in crate::lowering) fn instantiated_call_return(
        &mut self,
        type_params: &[TypeParamDef],
        params: &[smelt_hir::TypeId],
        args: &[smelt_hir::ExprId],
        return_ty: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &Body,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        self.instantiated_call_return_at(type_params, params, args, return_ty, (call, false), body)
    }

    /// [`Self::instantiated_call_return`]; with `checked`, the callee is an
    /// overload's body, typed at the checker's signature for its calls, and
    /// the checker's result and a callback's annotations bind a parameter its
    /// parameters name that the arguments leave open; so for a definition whose
    /// signature has no erased part, which keeps its parameters. One with an
    /// erased part may erase a parameter no argument holds: only one a passed
    /// argument holds outside a function type, and left open
    /// ([`Self::argument_left_open`]), is bound so.
    /// `orDefault<T>(value: any, fallback?: T): T` called without `fallback`
    /// answers the `undefined` it is given, and a `T` only a callback's
    /// parameters spell is the erased `T` of a demoted definition.
    pub(in crate::lowering) fn instantiated_call_return_at(
        &mut self,
        type_params: &[TypeParamDef],
        params: &[smelt_hir::TypeId],
        args: &[smelt_hir::ExprId],
        return_ty: smelt_hir::TypeId,
        (call, checked): (&oxc::ast::ast::CallExpression<'_>, bool),
        body: &Body,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let return_ty = self.view_parts_at_bound(type_params, return_ty);
        if type_params.is_empty()
            || !self.overload_constraint_contains_unresolved_type_param(return_ty)
        {
            return Ok(return_ty);
        }
        let resolved = self.checker_call_type(call.span.start, call.span.end);
        let held = |builder: &ModuleBuilder<'_>, name: smelt_hir::Symbol, bound| {
            builder.argument_left_open(bound)
                && params
                    .iter()
                    .take(args.len())
                    .any(|param| builder.type_param_in_value_position(*param, name))
        };
        // The checker's result binds a parameter the lowered parameters name,
        // and one only the return names in SOURCE (`emptyOf<T>(): T[]`,
        // `take(n): <T>(items: T[]) => T[]`, whose `T` is hoisted from the
        // returned signature): no argument infers it, the checker's instance
        // of the call is its one source, and the emitted call names it in a
        // turbofish. A parameter a source parameter names that lowering
        // dropped is neither: `invert<K, V>(obj: Record<K, V>): Record<V, K>`
        // stores `obj`'s keys as property keys, and the `K` the checker binds
        // from them (`1 | 2` for `{ 1: 'a' }`) is a claim about values that
        // are strings at run time (`Object.keys(obj) as K[]`).
        let source_parameters_name = self.checker_callee_parameters_name(call);
        let named = |builder: &ModuleBuilder<'_>, name: smelt_hir::Symbol, _| {
            params
                .iter()
                .any(|param| builder.mentions_type_param_named(*param, name))
                || source_parameters_name.as_ref().is_some_and(|named| {
                    crate::lowering::support::source_spelling(&builder.ctx.krate, name)
                        .is_some_and(|spelled| !named(spelled))
                })
        };
        let any = |_: &ModuleBuilder<'_>, _: smelt_hir::Symbol, _| true;
        let bindable: (Bindable<'_>, Bindable<'_>) =
            if checked || self.signature_keeps_its_type_params(params, return_ty) {
                (&named, &any)
            } else {
                (&held, &held)
            };
        let mut substitutions = self.call_type_bindings(
            type_params,
            params,
            args,
            (return_ty, bindable),
            (call, resolved),
            body,
        );
        // A parameter reachable only through a union has no Rust generic to carry
        // it, so the definition yields it erased, and a generator's yield type
        // has no conversion at the call: the result keeps what the definition
        // returns.
        if matches!(
            self.ctx.krate.types.get(return_ty),
            Some(Type::Generator { .. })
        ) {
            substitutions.retain(|name, _| {
                params
                    .iter()
                    .any(|param| self.mentions_outside_a_union(*param, *name))
            });
        }
        self.complete_callee_type_substitution(type_params, &mut substitutions);
        if let Some(claims) = self.checker_callee_claims(call) {
            for param in type_params {
                let is_taken = params
                    .iter()
                    .any(|ty| self.mentions_type_param_named(*ty, param.name));
                if !is_taken
                    && let Some(bound) = substitutions.get_mut(&param.name)
                    && self.is_claimed_by_caller(param.name, *bound, &claims)
                {
                    *bound = self.unknown_type(NotNewErasure::TypeArgument);
                }
            }
        }
        let substituted = self.substitute_type_params(return_ty, &substitutions);
        if self.renders_as_erased_function(substituted) {
            return Ok(self.argument_lists_at_bound(type_params, return_ty));
        }
        let result = self.widened_call_type(resolved, substituted);
        let span = self.span(call.span.start, call.span.end);
        self.call_result_shaped_by_checker(result, call, span)
    }

    /// Whether the arguments of a call left a type parameter they bound to
    /// `bound` open: nothing bound it, or only an erased value did. One an
    /// argument bound to a shape of its own (`items`' record, erased only in
    /// its field values) keeps that shape: the definition it is passed to
    /// answers the same value, and the checker's spelling of the type may
    /// lower to another representation of it.
    pub(in crate::lowering) fn argument_left_open(&self, bound: Option<smelt_hir::TypeId>) -> bool {
        bound.is_none_or(|bound| self.ctx.krate.types.get(bound) == Some(&Type::Unknown))
    }

    /// Whether a generic definition declared as `params` returning `return_ty`
    /// keeps its type parameters as Rust generics: no part of its signature is
    /// erased (an erased part may erase the parameters with it).
    pub(in crate::lowering) fn signature_keeps_its_type_params(
        &self,
        params: &[smelt_hir::TypeId],
        return_ty: smelt_hir::TypeId,
    ) -> bool {
        !params
            .iter()
            .chain([&return_ty])
            .any(|ty| self.type_holds_erased_part(*ty))
    }

    /// What each type parameter of a callee declared as `params` returning
    /// `return_ty` stands for in `call`, whose checker type is `resolved`: from
    /// the lowered arguments, an explicit type argument, the checker's result,
    /// a callback's own annotations and an assertion around the call. A
    /// parameter none of them names has no entry. The checker's result binds
    /// only one the first of `bindable` accepts, a callback's annotations only
    /// one the second does.
    pub(in crate::lowering) fn call_type_bindings(
        &mut self,
        type_params: &[TypeParamDef],
        params: &[smelt_hir::TypeId],
        args: &[smelt_hir::ExprId],
        (return_ty, (by_result, by_callbacks)): (smelt_hir::TypeId, (Bindable<'_>, Bindable<'_>)),
        (call, resolved): (
            &oxc::ast::ast::CallExpression<'_>,
            Option<smelt_hir::TypeId>,
        ),
        body: &Body,
    ) -> HashMap<smelt_hir::Symbol, smelt_hir::TypeId> {
        let mut substitutions = self.infer_call_type_bindings(type_params, params, args, body);
        // An `unknown` among the lowered arguments may be what Smelt lost and
        // not what the source says, so only without the checker's answer does
        // it stand for a candidate.
        if resolved.is_none() {
            self.widen_call_bindings(type_params, params, args, body, &mut substitutions);
        }
        let mut explicit_bindings: Vec<_> = self
            .explicit_call_type_bindings(type_params, call)
            .unwrap_or_default()
            .into_iter()
            .collect();
        explicit_bindings.sort_unstable_by_key(|(name, _)| name.0);
        for (name, explicit) in explicit_bindings {
            if substitutions
                .get(&name)
                .is_some_and(|bound| self.type_accepts_all_of(explicit, *bound))
            {
                substitutions.insert(name, explicit);
            }
        }
        self.bind_from_checker_result(type_params, by_result, return_ty, call, &mut substitutions);
        self.bind_from_callback_params(
            type_params,
            (params, by_callbacks),
            args,
            body,
            &mut substitutions,
        );
        self.bind_from_asserted_return(type_params, return_ty, call.span, &mut substitutions);
        substitutions
    }

    /// Bind each parameter still open that a callback's own parameters name:
    /// `reduce((sum, x: number) => sum + x, 0)` annotates the `T` TypeScript
    /// leaves `unknown` when the data comes last.
    fn bind_from_callback_params(
        &mut self,
        type_params: &[TypeParamDef],
        (params, bindable): (&[smelt_hir::TypeId], Bindable<'_>),
        args: &[smelt_hir::ExprId],
        body: &Body,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        let mut named = HashMap::new();
        for (param, arg) in params.iter().zip(args) {
            if let Some(Type::Function(declared)) = self.ctx.krate.types.get(*param).cloned()
                && let Some(Type::Function(given)) =
                    self.ctx.krate.types.get(Self::expr_ty(body, *arg)).cloned()
            {
                for (slot, annotated) in declared.params.iter().zip(&given.params) {
                    self.collect_instance_bindings(*slot, *annotated, &mut named);
                }
            }
        }
        for name in type_params.iter().map(|param| param.name) {
            if let Some(bound) = named.get(&name).copied()
                && bindable(self, name, substitutions.get(&name).copied())
                && !self.type_mentions_unknown(bound)
                && !self.mentions_type_params(bound, type_params)
            {
                substitutions.entry(name).or_insert(bound);
            }
        }
    }

    /// The result of one call of a function item whose declared return
    /// indexes a type parameter, from the return its callers read
    /// (`deferred`, see `ty/deferred_index.rs`); `None` when this call cannot
    /// evaluate it, and the caller keeps the erased declared return.
    ///
    /// The callee's parameters are bound as [`Self::instantiated_call_return`]
    /// binds them: from the lowered arguments, an explicit type argument
    /// replacing a binding it widens.
    pub(in crate::lowering) fn deferred_call_return(
        &mut self,
        type_params: &[TypeParamDef],
        params: &[smelt_hir::TypeId],
        args: &[smelt_hir::ExprId],
        deferred: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let mut substitutions = self.infer_call_type_bindings(type_params, params, args, body);
        let mut explicit_bindings: Vec<_> = self
            .explicit_call_type_bindings(type_params, call)
            .unwrap_or_default()
            .into_iter()
            .collect();
        explicit_bindings.sort_unstable_by_key(|(name, _)| name.0);
        for (name, explicit) in explicit_bindings {
            if substitutions
                .get(&name)
                .is_none_or(|bound| self.type_accepts_all_of(explicit, *bound))
            {
                substitutions.insert(name, explicit);
            }
        }
        let keys = self.literal_key_arguments_of(params, &call.arguments);
        self.evaluated_deferred_return(deferred, type_params, &substitutions, &keys, call.span)
    }

    /// Whether `ty` mentions any of `params` anywhere.
    pub(in crate::lowering) fn mentions_type_params(
        &self,
        ty: smelt_hir::TypeId,
        params: &[TypeParamDef],
    ) -> bool {
        self.ctx.krate.types.holds(ty, |kind| {
            kind.param()
                .is_some_and(|name| params.iter().any(|param| param.name == name))
        })
    }

    /// Whether type parameter `name` occurs in `ty` at a position no union encloses.
    fn mentions_outside_a_union(&self, ty: smelt_hir::TypeId, name: smelt_hir::Symbol) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(_)) | None => false,
            Some(Type::TypeParam { name: found, .. }) => *found == name,
            Some(other) => other
                .children()
                .any(|child| self.mentions_outside_a_union(child, name)),
        }
    }

    /// The bindings a call's explicit type arguments spell, if it has any that
    /// fit `type_params`. A selected overload may declare more parameters than
    /// the implementation these name, and then the spelling says nothing here.
    pub(in crate::lowering) fn explicit_call_type_bindings(
        &mut self,
        type_params: &[TypeParamDef],
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Option<HashMap<smelt_hir::Symbol, smelt_hir::TypeId>> {
        let explicit = call.type_arguments.as_ref()?;
        if explicit.params.len() > type_params.len() {
            return None;
        }
        let explicit = explicit
            .params
            .iter()
            .map(|argument| self.ts_type_to_hir(argument))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        self.type_argument_substitution(
            type_params,
            &explicit,
            self.span(call.span.start, call.span.end),
        )
        .ok()
    }

    /// Bind a callee's own type parameters from one call's lowered arguments,
    /// the way TypeScript's inference does: every position is a candidate.
    ///
    /// Naked type-parameter arguments go first. A direct value such as
    /// `initValue: T` is a stronger constraint than a callback body whose
    /// contextual `T` is still unresolved; processing the callback first can
    /// prematurely bind `T` from an incidental operation and then reject the
    /// concrete initializer.
    ///
    /// The first candidate only opens the binding. A later wider one replaces it
    /// ([`Self::widen_call_bindings`]): `T` in `iterate(5, handler, 0)` is
    /// `unknown` when `handler` returns `unknown`, although `0` came first.
    fn infer_call_type_bindings(
        &mut self,
        type_params: &[TypeParamDef],
        params: &[smelt_hir::TypeId],
        args: &[smelt_hir::ExprId],
        body: &Body,
    ) -> HashMap<smelt_hir::Symbol, smelt_hir::TypeId> {
        let mut substitutions = HashMap::new();
        let mut inference_inputs = params.iter().zip(args).collect::<Vec<_>>();
        inference_inputs.sort_by_key(|(param, _)| {
            !matches!(
                self.ctx.krate.types.get(**param),
                Some(Type::TypeParam { .. } | Type::Mapped(_))
            )
        });
        for (param, arg) in inference_inputs {
            let arg_ty = Self::expr_ty(body, *arg);
            let _ =
                self.infer_callee_type_bindings(type_params, *param, arg_ty, &mut substitutions);
        }
        substitutions
    }

    /// Bind each parameter the arguments left open, or bound to a type with an
    /// erased part or to the callee's own parameters (an argument lowered at
    /// the parameter's declared type), as the checker's result of the call does.
    ///
    /// A data-last call (`dropWhile((x: number) => x < 2)`) passes no value of
    /// `T`; TypeScript reads the callback and the call's context. Only a
    /// parameter `bindable` accepts is bound. For a generic callee whose
    /// signature keeps its parameters that is every one: Rust infers one from
    /// an argument, and the call names one only the return spells in a
    /// turbofish (`return_only_type_params` in codegen).
    pub(in crate::lowering) fn bind_from_checker_result(
        &mut self,
        type_params: &[TypeParamDef],
        bindable: Bindable<'_>,
        return_ty: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        let open = type_params
            .iter()
            .filter(|param| {
                substitutions.get(&param.name).is_none_or(|bound| {
                    self.type_mentions_unknown(*bound)
                        || self.mentions_type_params(*bound, type_params)
                }) && bindable(self, param.name, substitutions.get(&param.name).copied())
            })
            .map(|param| param.name)
            .collect::<Vec<_>>();
        if open.is_empty() {
            return;
        }
        let (start, end) = (call.span.start, call.span.end);
        let resolved = self
            .checker_call_type_id(start, end)
            .and_then(|id| self.checker_type_spelled(id));
        let mut found = HashMap::new();
        if resolved.is_none_or(|resolved| {
            !self.infer_callee_type_bindings(type_params, return_ty, resolved, &mut found)
        }) {
            found.clear();
        }
        // Inference takes nothing from the parameters of a function, which
        // bound a type from above. The checker's result is no candidate but
        // this very return at the types of the call, so what stands where the
        // return names a parameter is that parameter, there too: `allPass(fns)`
        // is `(data: number) => boolean` for `(data: T) => boolean`.
        if let Some(resolved) = resolved
            && matches!(self.ctx.krate.types.get(return_ty), Some(Type::Function(_)))
        {
            self.collect_instance_bindings(return_ty, resolved, &mut found);
        }
        for name in open {
            let bound = found
                .get(&name)
                .copied()
                .filter(|bound| self.settles_open_type_param(*bound, type_params))
                .or_else(|| self.type_param_of_caller(name, call));
            if let Some(bound) = bound {
                let bound = self.instance_of_type_param(name, bound);
                substitutions.insert(name, bound);
            }
        }
    }

    /// Bind each type parameter of `declared` that `params`, the parameters of
    /// arguments still to lower, name and that no lowered argument settled, as
    /// the checker did.
    ///
    /// Of a function none is: what it takes and returns is inferred with its
    /// body. A record holds functions whose types are fixed
    /// when it is built, so all it names is.
    pub(in crate::lowering) fn bind_deferred_from_instantiation(
        &mut self,
        (declared, params): (&[TypeParamDef], &[smelt_hir::TypeId]),
        call: &oxc::ast::ast::CallExpression<'_>,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        let mut named = Vec::new();
        for param in params {
            if !matches!(self.ctx.krate.types.get(*param), Some(Type::Function(_))) {
                self.collect_type_params(*param, &mut named);
            }
        }
        for name in named {
            let is_open = substitutions.get(&name).is_none_or(|bound| {
                self.type_mentions_unknown(*bound) || self.mentions_type_params(*bound, declared)
            });
            if is_open
                && let Some(bound) = self.instantiated_type_param(name, call)
                && self.settles_open_type_param(bound, declared)
            {
                let bound = self.instance_of_type_param(name, bound);
                substitutions.insert(name, bound);
            }
        }
    }

    /// What the type parameter `name` is, inferred as `inferred`: a list where
    /// TypeScript infers the tuple of an array literal
    /// ([`Self::inferred_tuple_as_list`]). An argument list is a tuple.
    pub(in crate::lowering) fn instance_of_type_param(
        &mut self,
        name: smelt_hir::Symbol,
        inferred: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        if self.ctx.argument_list_type_params.contains(&name) {
            inferred
        } else {
            self.inferred_tuple_as_list(inferred, false)
        }
    }

    /// The type the checker says the callee's parameter `name` is in `call`.
    fn instantiated_type_param(
        &mut self,
        name: smelt_hir::Symbol,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let instantiation =
            self.ts_facts?
                .instantiation(&self.path, call.span.start, call.span.end)?;
        if instantiation.overload {
            return None;
        }
        let source = self.ctx.krate.symbols.get(name)?;
        let (_, id) = instantiation
            .arguments
            .iter()
            .find(|(param, _)| param.as_str() == source)?;
        self.checker_type_spelled(*id)
    }

    /// The type the checker says the callee's parameter `name` is in `call`,
    /// where that names a type parameter of the caller: the `T` of `none<T>()`
    /// in `hold<T>`, another one than the `T` `none` declares.
    fn type_param_of_caller(
        &mut self,
        name: smelt_hir::Symbol,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let bound = self.instantiated_type_param(name, call)?;
        (self.overload_constraint_contains_unresolved_type_param(bound)
            && self.settles_open_type_param(bound, &[]))
        .then_some(bound)
    }

    /// Whether `bound`, the checker's answer for a type parameter no argument
    /// settled, is one to take: it has no part the checker left open, and names
    /// none of the callee's own `type_params`.
    pub(in crate::lowering) fn settles_open_type_param(
        &self,
        bound: smelt_hir::TypeId,
        type_params: &[TypeParamDef],
    ) -> bool {
        !self.type_mentions_unknown(bound)
            && !self.mentions_type_params(bound, type_params)
            && !self.type_mentions_void(bound)
            && !self.type_mentions_never(bound)
    }

    /// Replace bindings with the wider candidates of a call's arguments
    /// ([`Self::widen_call_binding`]).
    pub(in crate::lowering) fn widen_call_bindings(
        &mut self,
        type_params: &[TypeParamDef],
        params: &[smelt_hir::TypeId],
        args: &[smelt_hir::ExprId],
        body: &Body,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        for (param, arg) in params.iter().zip(args) {
            self.widen_call_binding(
                type_params,
                *param,
                Self::expr_ty(body, *arg),
                substitutions,
            );
        }
    }

    /// Replace a type parameter's binding with a wider candidate at one
    /// `expected`/`actual` position, walking the covariant positions: a
    /// callback's return is a candidate, and its parameters are not, because
    /// TypeScript prefers covariant candidates (`(acc: unknown) => number`
    /// with an init of `0` is `T = number`).
    ///
    /// A candidate is wider when it is `unknown`, or a union or optional holding
    /// the binding. An unrelated candidate (`both(numbers, strings)`, which tsc
    /// rejects) keeps the first binding here, and that is not a miscompile:
    /// codegen's call-site analysis classifies the two bindings as a `Conflict`
    /// and demotes the call to the erased form instead of emitting a signature
    /// rustc would reject (`generic_free_function_demotes_on_conflicting_bindings`
    /// and `callback_only_type_param_demotes_on_conflicting_call_site_evidence`
    /// in `smelt-codegen-rust` pin it). So this path needs no checked program.
    fn widen_call_binding(
        &mut self,
        type_params: &[TypeParamDef],
        expected: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        let (Some(expected_ty), Some(actual_ty)) = (
            self.ctx.krate.types.get(expected).cloned(),
            self.ctx.krate.types.get(actual).cloned(),
        ) else {
            return;
        };
        match (expected_ty, actual_ty) {
            (Type::TypeParam { name }, actual_ty) => {
                let Some(bound) = substitutions.get(&name).copied() else {
                    return;
                };
                let wider = match actual_ty {
                    Type::Unknown => true,
                    Type::Union(members) => members.contains(&bound),
                    Type::Optional(item, _) => item == bound,
                    _ => false,
                };
                if wider && type_params.iter().any(|param| param.name == name) {
                    substitutions.insert(name, actual);
                }
            }
            (Type::Function(declared), Type::Function(given)) => {
                self.widen_call_binding(
                    type_params,
                    declared.return_ty,
                    given.return_ty,
                    substitutions,
                );
            }
            (Type::List(declared), Type::List(given))
            | (Type::Set(declared), Type::Set(given))
            | (Type::Future(declared), Type::Future(given)) => {
                self.widen_call_binding(type_params, declared, given, substitutions);
            }
            (Type::Optional(declared, _), Type::Optional(given, _)) => {
                self.widen_call_binding(type_params, declared, given, substitutions);
            }
            (Type::Tuple(declared), Type::Tuple(given)) if declared.len() == given.len() => {
                for (item, given_item) in declared.into_iter().zip(given) {
                    self.widen_call_binding(type_params, item, given_item, substitutions);
                }
            }
            _ => {}
        }
    }

    /// Return whether `ty` is a function that Rust codegen renders as the
    /// fully-erased `SmeltErasedFunction`.
    ///
    /// Mirrors the codegen predicate: a non-async, non-throwing function whose
    /// single parameter is a rest list of erased items (`(...args: unknown[])
    /// => …`). Such a value carries no static parameter or return shape at the
    /// Rust ABI — every call returns `unknown` — so its declared return type
    /// must stay erased to match the runtime representation.
    fn renders_as_erased_function(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(Type::Function(function)) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        if function.is_async || function.may_throw || function.rest != Some(0) {
            return false;
        }
        if matches!(
            self.ctx.krate.types.get(function.return_ty),
            Some(Type::Future(_))
        ) {
            return false;
        }
        let [param] = function.params.as_slice() else {
            return false;
        };
        let Some(Type::List(item)) = self.ctx.krate.types.get(*param) else {
            return false;
        };
        matches!(
            self.ctx.krate.types.get(*item),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Never)
        )
    }

    /// Infer generic overload substitutions while checking argument compatibility.
    ///
    /// Two types `new Date` takes are compatible whatever their shapes. That
    /// says nothing about a type parameter in `expected`, so the shapes are
    /// matched first: `Box<T>` fed a `Box<number>` binds `T = number`.
    pub(in crate::lowering) fn infer_overload_type(
        &mut self,
        expected: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> bool {
        if !(self.is_date_constructor_arg_type(expected)
            && self.is_date_constructor_arg_type(actual))
        {
            return self.infer_by_shape(expected, actual, substitutions);
        }
        let mut found = substitutions.clone();
        if self.infer_by_shape(expected, actual, &mut found) {
            *substitutions = found;
        }
        true
    }

    /// [`Self::infer_overload_type`] by the shapes of the two types alone.
    fn infer_by_shape(
        &mut self,
        expected: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> bool {
        let expected = self.substitute_type_params(expected, substitutions);
        if expected == actual {
            return true;
        }
        let types = &self.ctx.krate.types;
        if types.is_closed_recursion(expected) && types.is_closed_recursion(actual) {
            return self.type_assignable_to(actual, expected);
        }
        // A mapped type over `T` (`Partial<T>`) binds `T` as `T` itself does:
        // TypeScript infers `T` through a homomorphic mapped type, and its
        // values are stored as `T`'s.
        if let Some(&Type::Mapped(base)) = self.ctx.krate.types.get(expected) {
            let actual = self.ctx.krate.types.stored(actual);
            return self.infer_overload_type(base, actual, substitutions);
        }
        // An `Iterable<T>` (the thunk answering its iterator,
        // `stmt::iterable_values`) fed an array or a set of `X` binds `T = X`:
        // both iterate their elements, and the slot converts the value to the
        // thunk at that element type (`drainIt(() => [true, false])`).
        if let Some(iterator) = self.iterable_thunk_iterator(expected)
            && let Some(Type::Generator { yield_ty, .. }) =
                self.ctx.krate.types.get(iterator).cloned()
            && let Some(Type::List(item) | Type::Set(item)) =
                self.ctx.krate.types.get(actual).cloned()
        {
            return self.infer_overload_type(yield_ty, item, substitutions);
        }
        match (
            self.ctx.krate.types.get(expected).cloned(),
            self.ctx.krate.types.get(actual).cloned(),
        ) {
            (Some(Type::TypeParam { name }), _) => {
                substitutions.insert(name, actual);
                true
            }
            (Some(Type::Unknown), _)
            | (_, Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)))
            | (Some(Type::Float), Some(Type::Int))
            | (Some(Type::Int), Some(Type::Float)) => true,
            // A property-key record's key takes any key: every key a record
            // stores went through `ToPropertyKey`.
            (Some(Type::PropKey), _) => true,
            // `x?: T` takes `undefined` off the argument's type and no other
            // absent value: a `number | null` makes `T` that type.
            (Some(Type::Optional(inner, absent)), Some(Type::Optional(_, other)))
                if absent != other
                    && matches!(
                        self.ctx.krate.types.get(inner),
                        Some(Type::TypeParam { .. })
                    ) =>
            {
                self.infer_overload_type(inner, actual, substitutions)
            }
            (Some(Type::Optional(expected_inner, _)), Some(Type::Optional(actual_inner, _))) => {
                (self.function_member_type(expected_inner).is_some()
                    && self.function_member_type(actual_inner).is_some())
                    || self.infer_overload_type(expected_inner, actual_inner, substitutions)
            }
            (Some(Type::Optional(..)), Some(Type::None(_))) => true,
            (Some(Type::Optional(inner, _)), _) if inner == actual => true,
            (Some(Type::Optional(inner, _)), _) => {
                self.infer_overload_type(inner, actual, substitutions)
            }
            // The actual argument may keep an `Optional` wrapper that
            // source-level narrowing (a `typeof` switch or truthiness guard)
            // already peeled — Smelt's erased locals are not re-typed across
            // narrowing. tsc validated the call, so match the payload type.
            (_, Some(Type::Optional(actual_inner, _))) => {
                self.infer_overload_type(expected, actual_inner, substitutions)
            }
            (Some(Type::List(expected_item)), Some(Type::List(actual_item)))
            | (Some(Type::Set(expected_item)), Some(Type::Set(actual_item)))
            | (Some(Type::Future(expected_item)), Some(Type::Future(actual_item))) => {
                self.infer_overload_type(expected_item, actual_item, substitutions)
            }
            // A generator binds slot by slot, like any other constructor whose
            // arguments the emitted type spells (`SmeltGenerator<Y, R, N>`):
            // `mk: () => Generator<T>` fed `nat: () => Generator<number>`
            // binds `T = number`.
            (
                Some(Type::Generator {
                    is_async: expected_async,
                    yield_ty: expected_yield,
                    return_ty: expected_return,
                    next_ty: expected_next,
                }),
                Some(Type::Generator {
                    is_async: actual_async,
                    yield_ty: actual_yield,
                    return_ty: actual_return,
                    next_ty: actual_next,
                }),
            ) => {
                expected_async == actual_async
                    && self.infer_overload_type(expected_yield, actual_yield, substitutions)
                    && self.infer_overload_type(expected_return, actual_return, substitutions)
                    && self.infer_overload_type(expected_next, actual_next, substitutions)
            }
            (
                Some(Type::Dict(expected_key, expected_value)),
                Some(Type::Dict(actual_key, actual_value)),
            )
            | (
                Some(Type::JsMap(expected_key, expected_value)),
                Some(Type::JsMap(actual_key, actual_value)),
            ) => {
                self.infer_overload_type(expected_key, actual_key, substitutions)
                    && self.infer_overload_type(expected_value, actual_value, substitutions)
            }
            // A record of one value type is a dictionary of its properties:
            // TypeScript spells `Record<K, V>` at `K = "a" | "b"` with its keys
            // (`zip(["a", "b"], [1, 2])` answers `{ a: number; b: number }`)
            // and infers `V` from each property of an object it is given.
            (Some(Type::Dict(..)), Some(Type::Class { .. })) => {
                self.uniform_dictionary(actual).is_some_and(|dictionary| {
                    self.infer_overload_type(expected, dictionary, substitutions)
                })
            }
            (Some(Type::Tuple(expected_items)), Some(Type::Tuple(actual_items))) => {
                expected_items.len() == actual_items.len()
                    && expected_items.into_iter().zip(actual_items).all(
                        |(expected_item, actual_item)| {
                            self.infer_overload_type(expected_item, actual_item, substitutions)
                        },
                    )
            }
            (Some(Type::Tuple(expected_items)), Some(Type::List(actual_item))) => {
                expected_items.into_iter().all(|expected_item| {
                    self.infer_overload_type(expected_item, actual_item, substitutions)
                })
            }
            (
                Some(Type::Class {
                    name: expected_name,
                    args: expected_args,
                }),
                Some(Type::Class {
                    name: actual_name,
                    args: actual_args,
                }),
            ) => {
                expected_name == actual_name
                    && expected_args.len() == actual_args.len()
                    && expected_args.into_iter().zip(actual_args).all(
                        |(expected_arg, actual_arg)| {
                            self.infer_overload_type(expected_arg, actual_arg, substitutions)
                        },
                    )
            }
            (Some(Type::Function(expected_function)), Some(Type::Function(actual_function))) => {
                self.infer_overload_function_type(
                    &expected_function,
                    &actual_function,
                    substitutions,
                )
            }
            (Some(Type::Union(expected_items)), _) => {
                self.infer_overload_union_branch(expected_items, actual, substitutions)
            }
            (_, Some(Type::Union(actual_items))) => {
                self.infer_overload_actual_union_branch(expected, actual_items, substitutions)
            }
            _ => false,
        }
    }

    /// Infer against the first compatible expected union member and keep its substitutions.
    ///
    /// Structural members are tried before a naked type-parameter arm. For a
    /// signature like `readonly U[] | U` (remeda's `flatMap` callback return),
    /// inferring from a `number[]` argument must destructure the `U[]` arm to
    /// bind `U = number`, not greedily bind the bare `U` arm to the whole
    /// `number[]`. This mirrors tsc, where inference from a naked type parameter
    /// has lower priority than structural inference, and it is order-independent:
    /// union members are interned in a canonical (sorted) order, so relying on
    /// source spelling order here would be unstable.
    pub(in crate::lowering) fn infer_overload_union_branch(
        &mut self,
        expected_items: Vec<smelt_hir::TypeId>,
        actual: smelt_hir::TypeId,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> bool {
        let (bare_params, structural): (Vec<_>, Vec<_>) =
            expected_items.into_iter().partition(|item| {
                matches!(
                    self.ctx.krate.types.get(*item),
                    Some(Type::TypeParam { .. } | Type::Mapped(_))
                )
            });
        for item in structural.into_iter().chain(bare_params) {
            let mut branch_substitutions = substitutions.clone();
            if self.infer_overload_type(item, actual, &mut branch_substitutions) {
                *substitutions = branch_substitutions;
                return true;
            }
        }
        false
    }

    /// Infer against the first compatible actual union member and keep its substitutions.
    pub(in crate::lowering) fn infer_overload_actual_union_branch(
        &mut self,
        expected: smelt_hir::TypeId,
        actual_items: Vec<smelt_hir::TypeId>,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> bool {
        for item in actual_items {
            let mut branch_substitutions = substitutions.clone();
            if self.infer_overload_type(expected, item, &mut branch_substitutions) {
                *substitutions = branch_substitutions;
                return true;
            }
        }
        false
    }

    /// Infer compatibility for function-typed overload parameters.
    pub(in crate::lowering) fn infer_overload_function_type(
        &mut self,
        expected: &FunctionType,
        actual: &FunctionType,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> bool {
        // An `async` callback and a sync-spelled `(...) => Promise<U>` slot are
        // the same TypeScript type; the async bit only differs in spelling. The
        // mismatch is bridged when the sync-spelled side's return is
        // Promise-shaped (or erased), and the return comparison below aligns
        // the Future wrapping.
        if expected.is_async != actual.is_async {
            let sync_return = if expected.is_async {
                actual.return_ty
            } else {
                expected.return_ty
            };
            if !self.future_shaped_return(sync_return) {
                return false;
            }
        }
        // An argument list (`(...args: A) => R`, Rule A of
        // `docs/design/variadic-callable-generics.md`) takes a callback of any
        // fixed arity and binds `A` to the tuple of its trailing parameters, as
        // TypeScript does. A callback whose own rest list covers the whole
        // argument list (`(...xs: number[]) => R`) binds `A` to that list
        // (`A = number[]`, packed as for any rest). The return is then
        // compared as for any callback.
        if let Some(index) = expected
            .rest
            .filter(|index| index + 1 == expected.params.len())
            && let Some((expected_fixed, [list_param])) = expected.params.split_at_checked(index)
            && let Some(Type::TypeParam { name }) = self.ctx.krate.types.get(*list_param).cloned()
            && self.ctx.argument_list_type_params.contains(&name)
            && !substitutions.contains_key(&name)
            && let Some((actual_fixed, actual_tail)) = actual.params.split_at_checked(index)
            && (actual.rest.is_none() || actual.rest == Some(index) && actual_tail.len() == 1)
        {
            let mut actual_substitutions = HashMap::new();
            for (expected_param, actual_param) in expected_fixed.iter().zip(actual_fixed) {
                let expected_param = self.substitute_type_params(*expected_param, substitutions);
                if !self.infer_callable_parameter_type(
                    expected_param,
                    *actual_param,
                    &mut actual_substitutions,
                ) {
                    return false;
                }
            }
            let list = match (actual.rest, actual_tail) {
                (Some(_), [own_rest]) => *own_rest,
                _ => self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Tuple(actual_tail.to_vec())),
            };
            substitutions.insert(name, list);
            let actual_return_ty =
                self.substitute_type_params(actual.return_ty, &actual_substitutions);
            return self.infer_overload_type(expected.return_ty, actual_return_ty, substitutions);
        }
        // A generic or erased rest (`(...args: A) => R` with `A extends
        // any[]`, which lowers to its erased constraint, or `(...args: any[])
        // => R`) takes a callback of any fixed arity: TypeScript binds `A` to
        // the tuple of its parameters. Smelt keeps the erased rest, as it does
        // for an `any` argument, and binds the rest of the signature (the
        // return `R`) from the callback.
        let rest_ty = expected
            .rest
            .filter(|index| index + 1 == expected.params.len())
            .and_then(|index| expected.params.get(index))
            .map(|rest| self.substitute_type_params(*rest, substitutions));
        let generic_rest = actual.rest.is_none()
            && expected
                .rest
                .is_some_and(|index| actual.params.len() >= index)
            && rest_ty.is_some_and(|rest| match self.ctx.krate.types.get(rest) {
                Some(Type::TypeParam { .. } | Type::Mapped(_)) => true,
                Some(Type::List(item)) => {
                    matches!(self.ctx.krate.types.get(*item), Some(Type::Unknown))
                }
                _ => false,
            });
        if actual.params.len() > expected.params.len()
            && !generic_rest
            && (actual.rest != actual.params.len().checked_sub(1)
                || actual.params.len() != expected.params.len() + 1)
        {
            return false;
        }
        let compared = expected
            .rest
            .filter(|_| generic_rest)
            .unwrap_or(expected.params.len());
        let mut actual_substitutions = HashMap::new();
        for (expected_param, actual_param) in
            expected.params.iter().take(compared).zip(&actual.params)
        {
            let expected_param = self.substitute_type_params(*expected_param, substitutions);
            if !self.infer_callable_parameter_type(
                expected_param,
                *actual_param,
                &mut actual_substitutions,
            ) {
                return false;
            }
        }
        let actual_return_ty = self.substitute_type_params(actual.return_ty, &actual_substitutions);
        if self.infer_overload_type(expected.return_ty, actual_return_ty, substitutions) {
            return true;
        }
        // Async-vs-sync spelling can leave exactly one return Future-wrapped
        // (`Promise<U>` vs the async body's bare `U`); compare the unwrapped
        // payloads in that case.
        if expected.is_async != actual.is_async {
            match (
                self.future_payload_type(expected.return_ty),
                self.future_payload_type(actual_return_ty),
            ) {
                (Some(expected_inner), None) => {
                    return self.infer_overload_type(
                        expected_inner,
                        actual_return_ty,
                        substitutions,
                    );
                }
                (None, Some(actual_inner)) => {
                    return self.infer_overload_type(
                        expected.return_ty,
                        actual_inner,
                        substitutions,
                    );
                }
                _ => {}
            }
        }
        false
    }

    /// Return whether a sync-spelled callback return type is Promise-shaped
    /// (or erased enough to stand in for one) for async-spelling bridging.
    fn future_shaped_return(&self, return_ty: smelt_hir::TypeId) -> bool {
        matches!(
            self.ctx
                .krate
                .types
                .get(self.type_param_constraint_or_self(return_ty)),
            Some(Type::Future(_) | Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_))
        )
    }

    /// Return the payload type of a `Future`-shaped type, if it is one.
    fn future_payload_type(&self, ty: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(Type::Future(inner)) => Some(*inner),
            _ => None,
        }
    }

    /// Check that an actual callback can accept the input required by an overload parameter.
    pub(in crate::lowering) fn infer_callable_parameter_type(
        &mut self,
        required_input: smelt_hir::TypeId,
        actual_param: smelt_hir::TypeId,
        actual_substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> bool {
        let actual_param = self.substitute_type_params(actual_param, actual_substitutions);
        if actual_param == required_input {
            return true;
        }
        match self.ctx.krate.types.get(actual_param).cloned() {
            Some(Type::TypeParam { name }) => {
                actual_substitutions.insert(name, required_input);
                true
            }
            Some(Type::Unknown) => true,
            _ => self.infer_overload_type(actual_param, required_input, actual_substitutions),
        }
    }
}
