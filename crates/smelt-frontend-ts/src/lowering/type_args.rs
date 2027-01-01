//! The type arguments of a source call, construction or function value.
//!
//! TypeScript's checker decides them (`TsTypeFacts::instantiation`): explicit,
//! inferred or a default, one per type parameter the resolved signature
//! declares. This module says each in HIR, or why it cannot, on the node that
//! names the item (`smelt_hir::TypeArguments`). It never works one out from the
//! lowered arguments: in `fill<T, U>(xs: (T | U)[], u: U)` they do not say
//! which part of the list is `T`.

mod checker_parts;

use std::collections::HashMap;

use smelt_hir::type_normalize::{admit_undefined, is_checked_at_once, peel_optional};
use smelt_hir::{
    Body, ExprId, Item, ItemId, ParameterList, Span, Symbol, Type, TypeArgument, TypeArgumentValue,
    TypeArguments, TypeId, UnresolvedTypeArgument,
};
use smelt_ts_model::{TsTypeId, TsTypeKind};

use super::{ModuleBuilder, erasure::NotNewErasure, support};
use checker_parts::type_param_parts;

impl ModuleBuilder<'_> {
    /// The type arguments of the call or `new` at `span`.
    pub(in crate::lowering) fn source_type_args(&mut self, span: oxc::span::Span) -> TypeArguments {
        self.type_args_at(span, false)
    }

    /// The type arguments of `call`; see [`Self::state_claims`].
    pub(in crate::lowering) fn source_call_type_args(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> TypeArguments {
        let mut stated = self.type_args_at(call.span, false);
        self.state_claims(call, &mut stated);
        stated
    }

    /// States the arguments of `call` that are a claim about its answer
    /// ([`Self::is_claimed_by_caller`]) as the untyped value that it answers.
    fn state_claims(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        stated: &mut TypeArguments,
    ) {
        let TypeArguments::Each(arguments) = stated else {
            return;
        };
        let Some(claims) = self.checker_callee_claims(call) else {
            return;
        };
        for argument in arguments {
            if let TypeArgumentValue::Resolved(ty) = argument.value
                && self.is_claimed_by_caller(argument.param, ty, &claims)
            {
                argument.value =
                    TypeArgumentValue::Resolved(self.unknown_type(NotNewErasure::TypeArgument));
            }
        }
    }

    /// Whether only the caller says what type `call` answers: it names one that no
    /// parameter of the function is of.
    pub(in crate::lowering) fn names_its_answer(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> bool {
        let TypeArguments::Each(arguments) = self.type_args_at(call.span, true) else {
            return false;
        };
        let Some(claims) = self.checker_callee_claims(call) else {
            return false;
        };
        arguments.iter().any(|argument| {
            matches!(argument.value, TypeArgumentValue::Resolved(ty)
                if self.is_claimed_by_caller(argument.param, ty, &claims))
        })
    }

    /// Whether a call that gives the type parameter `param` the type `given` only claims
    /// that its answer is one, of which `claims` tells ([`Self::checker_callee_claims`]):
    /// nothing the call was given is (`get<T>(key: string): T`). The answer is then read as
    /// `super::claimed_results` says.
    pub(in crate::lowering) fn is_claimed_by_caller(
        &self,
        param: Symbol,
        given: TypeId,
        claims: impl Fn(&str) -> bool,
    ) -> bool {
        is_checked_at_once(&self.ctx.krate.types, given)
            && support::source_spelling(&self.ctx.krate, param).is_some_and(claims)
    }

    /// [`Self::source_type_args`]. An overload's arguments are those of its own
    /// type parameters, which only its own body declares: `own_body` where the
    /// call reaches that, and not the implementation behind it.
    fn type_args_at(&mut self, span: oxc::span::Span, own_body: bool) -> TypeArguments {
        let Some(facts) = self.ts_facts else {
            return TypeArguments::NOT_ASKED;
        };
        let Some(instantiation) = facts.instantiation(&self.path, span.start, span.end) else {
            return TypeArguments::Unresolved(UnresolvedTypeArgument::NotInstantiated);
        };
        if instantiation.overload && !own_body {
            return TypeArguments::Unresolved(UnresolvedTypeArgument::OtherSignature);
        }
        TypeArguments::Each(
            instantiation
                .arguments
                .iter()
                .map(|(name, ty)| TypeArgument {
                    param: self.intern_type_name(name),
                    value: self.type_argument(*ty),
                })
                .collect(),
        )
    }

    /// The type arguments of `call`, which enters the function `item`: one that a
    /// source parameter names and no lowered one does is not stated
    /// ([`UnresolvedTypeArgument::DroppedByLowering`]). One that only takes an
    /// argument of `args` that may be absent admits that
    /// ([`Self::admit_absent_arguments`]).
    pub(in crate::lowering) fn call_type_args(
        &mut self,
        item: ItemId,
        call: &oxc::ast::ast::CallExpression<'_>,
        own_body: bool,
        (args, body): (&[ExprId], &Body),
    ) -> TypeArguments {
        let mut stated = self.type_args_at(call.span, own_body);
        self.admit_absent_arguments(&mut stated, item, args, body);
        let Item::Function(function) = self.item_ref(item) else {
            self.state_claims(call, &mut stated);
            return stated;
        };
        let lowered: Vec<TypeId> = function.params.iter().map(|param| param.ty).collect();
        let dropped: Vec<String> = function
            .type_params
            .iter()
            .filter(|own| {
                !lowered
                    .iter()
                    .any(|param| self.mentions_type_param_named(*param, own.name))
            })
            .filter_map(|own| support::source_spelling(&self.ctx.krate, own.name))
            .map(str::to_owned)
            .collect();
        self.state_claims(call, &mut stated);
        let TypeArguments::Each(arguments) = &mut stated else {
            return stated;
        };
        let Some(names) = self.checker_callee_parameters_name(call) else {
            return stated;
        };
        for argument in arguments {
            let Some(name) = support::source_spelling(&self.ctx.krate, argument.param) else {
                continue;
            };
            if dropped.iter().any(|own| own == name) && names(name) {
                argument.value =
                    TypeArgumentValue::Unresolved(UnresolvedTypeArgument::DroppedByLowering);
            }
        }
        stated
    }

    /// The one of `declared`, a function's type parameters, that the checker calls
    /// `param`. The caller may have a parameter of the same name in scope, so the
    /// two are one by what the source calls them.
    fn declared_as(&self, declared: &[Symbol], param: Symbol) -> Option<Symbol> {
        let name = support::source_spelling(&self.ctx.krate, param)?;
        declared
            .iter()
            .copied()
            .find(|own| support::source_spelling(&self.ctx.krate, *own) == Some(name))
    }

    /// Let each type parameter of `item` that takes one of `args` as it is be
    /// absent where that argument may be: the checker types `const last = xs[9]` as
    /// a `string`, and `same(last)` is `same<string | undefined>` where the program
    /// tests `last`. A parameter that is a part of another type (`xs: T[]`) stays:
    /// the list given has no room for an absent one.
    fn admit_absent_arguments(
        &mut self,
        stated: &mut TypeArguments,
        item: ItemId,
        args: &[ExprId],
        body: &Body,
    ) {
        let (TypeArguments::Each(arguments), Item::Function(function)) =
            (stated, self.item_ref(item))
        else {
            return;
        };
        let lowered: Vec<TypeId> = function.params.iter().map(|param| param.ty).collect();
        let declared: Vec<Symbol> = function.type_params.iter().map(|own| own.name).collect();
        for argument in arguments {
            let TypeArgumentValue::Resolved(ty) = argument.value else {
                continue;
            };
            let Some(own) = self.declared_as(&declared, argument.param) else {
                continue;
            };
            let takes = |param: TypeId| {
                matches!(self.ctx.krate.types.get(param), Some(Type::TypeParam { name })
                    if *name == own)
            };
            let is_part = lowered
                .iter()
                .any(|param| !takes(*param) && self.mentions_type_param_named(*param, own));
            let may_be_absent = lowered.iter().zip(args).any(|(param, arg)| {
                let given = Self::expr_ty(body, *arg);
                takes(*param) && matches!(peel_optional(&self.ctx.krate.types, given), (_, true, _))
            });
            if may_be_absent && !is_part {
                let types = &mut self.ctx.krate.types;
                argument.value = TypeArgumentValue::Resolved(admit_undefined(types, ty));
            }
        }
    }

    /// What the checker says each of `type_params`, those of the callee, stands
    /// for in the call at `span`, where it says so: `any` is the erased type.
    pub(in crate::lowering) fn checked_call_type_bindings(
        &mut self,
        type_params: &[smelt_hir::TypeParamDef],
        span: oxc::span::Span,
    ) -> HashMap<Symbol, TypeId> {
        let Some(instantiation) = self
            .ts_facts
            .and_then(|facts| facts.instantiation(&self.path, span.start, span.end))
            .filter(|instantiation| !instantiation.overload)
        else {
            return HashMap::new();
        };
        let mut bindings = HashMap::new();
        for param in type_params {
            let spelled = support::source_spelling(&self.ctx.krate, param.name);
            let stated = (instantiation.arguments.iter())
                .find(|(name, _)| Some(name.as_str()) == spelled)
                .map(|(_, ty)| *ty);
            let bound = match stated.map(|ty| self.type_argument_value(ty)) {
                Some(TypeArgumentValue::Resolved(ty)) => ty,
                // The value is made at the call: left out, it would be typed by
                // the callee's own parameter, which nothing there declares.
                Some(TypeArgumentValue::Unresolved(UnresolvedTypeArgument::AnyType)) => {
                    self.unknown_type(NotNewErasure::TypeArgument)
                }
                Some(TypeArgumentValue::Unresolved(_)) | None => continue,
            };
            bindings.insert(param.name, bound);
        }
        bindings
    }

    /// The checker's type argument `id`, in this scope's terms. It names a
    /// type without the program holding a value of it, so a type nothing else
    /// spells is only mentioned.
    fn type_argument(&mut self, id: TsTypeId) -> TypeArgumentValue {
        let before = self.ctx.krate.types.set_mentioning(true);
        let value = self.type_argument_value(id);
        self.ctx.krate.types.set_mentioning(before);
        value
    }

    /// [`Self::type_argument`], interning as the caller set it up to.
    fn type_argument_value(&mut self, id: TsTypeId) -> TypeArgumentValue {
        let kind = self
            .ts_facts
            .and_then(|facts| facts.types.get(id))
            .map(|ty| &ty.kind);
        match kind {
            // The source's own `unknown`, or a parameter nothing constrains.
            Some(TsTypeKind::Unknown) => {
                TypeArgumentValue::Resolved(self.unknown_type(NotNewErasure::TypeArgument))
            }
            Some(TsTypeKind::Any) => TypeArgumentValue::Unresolved(UnresolvedTypeArgument::AnyType),
            _ => self.checker_type_spelled(id).map_or(
                TypeArgumentValue::Unresolved(UnresolvedTypeArgument::NotSpelled),
                TypeArgumentValue::Resolved,
            ),
        }
    }

    /// The type arguments of the function `item` read as a value of type
    /// `function_ty` at `span`: what its declared signature stands for there.
    /// Where the lowered value is still at the declared signature, the slot the
    /// checker resolved for it says so (`twice(2, identity)`); a value no slot
    /// instantiates has none.
    pub(in crate::lowering) fn value_type_args(
        &mut self,
        item: ItemId,
        function_ty: TypeId,
        span: Span,
    ) -> TypeArguments {
        let Item::Function(function) = self.item_ref(item) else {
            return TypeArguments::SYNTHESIZED_USE;
        };
        let names: Vec<Symbol> = function
            .type_params
            .iter()
            .map(|param| param.name)
            .collect();
        let params: Vec<TypeId> = function.params.iter().map(|param| param.ty).collect();
        let declared = ParameterList {
            types: &params,
            rest: function.rest,
        };
        let result = function.return_ty;
        if names.is_empty() {
            return TypeArguments::Each(Vec::new());
        }
        let before = self.ctx.krate.types.set_mentioning(true);
        let mut bindings = self.instance_bindings(declared, result, function_ty);
        let slot = self
            .ts_facts
            .and_then(|facts| facts.generic_value_slot(&self.path, span.start, span.end));
        let instance = match slot {
            Some(slot) => self.checker_type_spelled(slot),
            None => self
                .expected_of_name
                .filter(|(start, _)| *start == span.start)
                .map(|(_, expected)| expected)
                .filter(|expected| {
                    // A place of a signature that is generic itself takes no instance.
                    !matches!(self.ctx.krate.types.get(*expected), Some(Type::Function(place))
                        if !place.type_params.is_empty())
                        && !self.type_mentions_out_of_scope_type_param(*expected)
                }),
        };
        if bindings.is_empty()
            && let Some(instance) = instance
        {
            bindings = self.instance_bindings(declared, result, instance);
        }
        self.ctx.krate.types.set_mentioning(before);
        // Both `any` and `unknown` lower to the erased type, and only `unknown`
        // is something the source says `T` is: the part of the slot that
        // stands for `T` tells which.
        let parts = self
            .ts_facts
            .zip(slot)
            .and_then(|(facts, slot)| {
                let declared = facts.type_id_at(&self.path, span.start, span.end)?;
                Some(type_param_parts(facts, declared, slot))
            })
            .unwrap_or_default();
        let erased = |this: &mut Self, param: Symbol| {
            let part = this
                .ctx
                .krate
                .symbols
                .get(param)
                .and_then(|name| parts.get(name).copied());
            part.map_or(
                TypeArgumentValue::Unresolved(UnresolvedTypeArgument::NotInstantiated),
                |part| this.type_argument(part),
            )
        };
        TypeArguments::Each(
            names
                .into_iter()
                .map(|param| TypeArgument {
                    param,
                    value: match bindings.get(&param) {
                        None => {
                            TypeArgumentValue::Unresolved(UnresolvedTypeArgument::NotInstantiated)
                        }
                        Some(ty)
                            if matches!(self.ctx.krate.types.get(*ty), Some(Type::Unknown)) =>
                        {
                            erased(self, param)
                        }
                        Some(ty) => TypeArgumentValue::Resolved(*ty),
                    },
                })
                .collect(),
        )
    }

    /// What each type parameter in the signature that takes `declared` and
    /// answers `result` is in the function type `instance`; none when that is
    /// the declared signature itself. An instance may take fewer parameters, as
    /// a callback may be passed more arguments than it declares and the other
    /// way round.
    fn instance_bindings(
        &mut self,
        declared: ParameterList<'_>,
        result: TypeId,
        instance: TypeId,
    ) -> HashMap<Symbol, TypeId> {
        let mut bindings = HashMap::new();
        let Some(Type::Function(value)) = self.ctx.krate.types.get(instance).cloned() else {
            return bindings;
        };
        for (own, actual) in self.signature_parts(declared, result, &value) {
            if own != actual {
                self.collect_instance_bindings(own, actual, &mut bindings);
            }
        }
        bindings
    }
}
