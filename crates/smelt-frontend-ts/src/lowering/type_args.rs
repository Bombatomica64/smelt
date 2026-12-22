//! The type arguments of a source call, construction or function value.
//!
//! TypeScript's checker decides them (`TsTypeFacts::instantiation`): explicit,
//! inferred or a default, one per type parameter the resolved signature
//! declares. This module says each in HIR, or why it cannot, on the node that
//! names the item (`smelt_hir::TypeArguments`). It never works one out from the
//! lowered arguments: in `fill<T, U>(xs: (T | U)[], u: U)` they do not say
//! which part of the list is `T`.

use std::collections::HashMap;

use smelt_hir::{
    Item, Type, TypeArgument, TypeArgumentValue, TypeArguments, TypeId, UnresolvedTypeArgument,
};
use smelt_ts_model::{TsTypeId, TsTypeKind};

use super::ModuleBuilder;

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
                    param: self.intern_source_name(name),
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
    /// `function_ty`: what its declared signature stands for there. A value
    /// still at the declared signature is not instantiated.
    pub(in crate::lowering) fn value_type_args(
        &mut self,
        item: smelt_hir::ItemId,
        function_ty: TypeId,
    ) -> TypeArguments {
        let Item::Function(function) = self.item_ref(item) else {
            return TypeArguments::SYNTHESIZED_USE;
        };
        let names: Vec<_> = function
            .type_params
            .iter()
            .map(|param| param.name)
            .collect();
        let mut declared: Vec<TypeId> = function.params.iter().map(|param| param.ty).collect();
        declared.push(function.return_ty);
        let Some(Type::Function(value)) = self.ctx.krate.types.get(function_ty).cloned() else {
            return TypeArguments::Unresolved(UnresolvedTypeArgument::NotInstantiated);
        };
        let mut actual = value.params;
        actual.push(value.return_ty);
        let mut bindings = HashMap::new();
        if !names.is_empty() && actual.len() == declared.len() && actual != declared {
            for (declared, actual) in declared.into_iter().zip(actual) {
                self.collect_instance_bindings(declared, actual, &mut bindings);
            }
        }
        TypeArguments::Each(
            names
                .into_iter()
                .map(|param| TypeArgument {
                    param,
                    value: bindings.get(&param).copied().map_or(
                        TypeArgumentValue::Unresolved(UnresolvedTypeArgument::NotInstantiated),
                        TypeArgumentValue::Resolved,
                    ),
                })
                .collect(),
        )
    }
}
