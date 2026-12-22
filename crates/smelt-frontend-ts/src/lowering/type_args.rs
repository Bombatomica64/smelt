//! The type arguments of a source call, construction or function value.
//!
//! TypeScript's checker decides them (`TsTypeFacts::instantiation`): explicit,
//! inferred or a default, one per type parameter the resolved signature
//! declares. This module says each in HIR, or why it cannot, on the node that
//! names the item (`smelt_hir::TypeArguments`). It never works one out from the
//! lowered arguments: in `fill<T, U>(xs: (T | U)[], u: U)` they do not say
//! which part of the list is `T`.

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Item, ItemId, Span, Symbol, Type, TypeArgument, TypeArgumentValue, TypeArguments, TypeId,
    UnresolvedTypeArgument,
};
use smelt_ts_model::{TsTypeId, TsTypeKind};

use super::ModuleBuilder;
use super::checker_types::checker_type_children;

impl ModuleBuilder<'_> {
    /// The type arguments of the call or `new` at `span`.
    pub(in crate::lowering) fn source_type_args(&mut self, span: oxc::span::Span) -> TypeArguments {
        let Some(facts) = self.ts_facts else {
            return TypeArguments::NOT_ASKED;
        };
        let Some(instantiation) = facts.instantiation(&self.path, span.start, span.end) else {
            return TypeArguments::Unresolved(UnresolvedTypeArgument::NotInstantiated);
        };
        if instantiation.overload {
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
                TypeArgumentValue::Resolved(self.ctx.krate.types.intern(Type::Unknown))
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
        let mut declared: Vec<TypeId> = function.params.iter().map(|param| param.ty).collect();
        declared.push(function.return_ty);
        if names.is_empty() {
            return TypeArguments::Each(Vec::new());
        }
        let before = self.ctx.krate.types.set_mentioning(true);
        let mut bindings = self.instance_bindings(&declared, function_ty);
        let slot = self
            .ts_facts
            .and_then(|facts| facts.generic_value_slot(&self.path, span.start, span.end));
        if bindings.is_empty()
            && let Some(slot) = slot
            && let Some(slot_ty) = self.checker_type_spelled(slot)
        {
            bindings = self.instance_bindings(&declared, slot_ty);
        }
        self.ctx.krate.types.set_mentioning(before);
        // Both `any` and `unknown` lower to the erased type; only `unknown` is
        // something the source says `T` is.
        let says_any = slot.is_some_and(|slot| self.checker_type_mentions_any(slot));
        let types = &self.ctx.krate.types;
        TypeArguments::Each(
            names
                .into_iter()
                .map(|param| TypeArgument {
                    param,
                    value: match bindings.get(&param) {
                        None => {
                            TypeArgumentValue::Unresolved(UnresolvedTypeArgument::NotInstantiated)
                        }
                        Some(ty) if says_any && matches!(types.get(*ty), Some(Type::Unknown)) => {
                            TypeArgumentValue::Unresolved(UnresolvedTypeArgument::AnyType)
                        }
                        Some(ty) => TypeArgumentValue::Resolved(*ty),
                    },
                })
                .collect(),
        )
    }

    /// What each type parameter in the signature `declared` (its parameters,
    /// then its result) is in the function type `instance`; none when that is
    /// the declared signature itself. An instance may take fewer parameters, as
    /// a callback may be passed more arguments than it declares and the other
    /// way round.
    fn instance_bindings(
        &mut self,
        declared: &[TypeId],
        instance: TypeId,
    ) -> HashMap<Symbol, TypeId> {
        let mut bindings = HashMap::new();
        let Some(Type::Function(value)) = self.ctx.krate.types.get(instance).cloned() else {
            return bindings;
        };
        let Some((result, params)) = declared.split_last() else {
            return bindings;
        };
        let pairs = params
            .iter()
            .copied()
            .zip(value.params.iter().copied())
            .chain([(*result, value.return_ty)]);
        for (own, actual) in pairs {
            if own != actual {
                self.collect_instance_bindings(own, actual, &mut bindings);
            }
        }
        bindings
    }

    /// Whether the checker's function type `slot` has an `any` in it.
    fn checker_type_mentions_any(&self, slot: TsTypeId) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let mut pending = vec![slot];
        let mut seen = HashSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            match facts.types.get(id).map(|ty| &ty.kind) {
                Some(TsTypeKind::Any) => return true,
                Some(TsTypeKind::Object(object)) => {
                    for signature in &object.call_signatures {
                        pending.push(signature.return_type);
                        pending.extend(signature.parameters.iter().map(|param| param.ty));
                    }
                }
                _ => {}
            }
            pending.extend(checker_type_children(facts, id));
        }
        false
    }
}
