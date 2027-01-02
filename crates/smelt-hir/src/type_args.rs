//! The type arguments one use of a generic item takes.
//!
//! `identity(2)` uses `identity<T>` at `T = number`; `new Box(2)` uses `Box<T>`
//! at `T = number`; `twice(2, identity)` uses `identity` as a value at
//! `T = number`. The source's own checker decides them, from explicit
//! arguments, inference or a default, and that decision is a fact of the use:
//! it cannot be worked out again from the lowered operands. `early<number |
//! null>(null, 3)` passes a bare `null`, and `fill<T, U>(xs: (T | U)[], u: U)`
//! does not say which part of its list is `T`.
//!
//! # Where it is written
//!
//! On the node that names the item: [`crate::ExprKind::Item`] (the callee of a
//! call, or the target a function value forwards to), `Method`,
//! `OptionalMethod`, `StaticDispatch` and `New`. MIR carries it beside the
//! function it calls. A pass that rebuilds one of these nodes has to say what
//! it does with the arguments, because there is no such node without them.
//!
//! # Which parameters
//!
//! The item's own, in declaration order: a function's or method's
//! `Function::type_params`, a constructed class's `Class::type_params`. A
//! method does not repeat its class's parameters; the receiver's type holds
//! those.
//!
//! # A missing argument
//!
//! An argument nobody can state is [`TypeArgumentValue::Unresolved`] with the
//! reason. It is never recorded as `unknown`, which is a type the source can
//! really pass (`identity<unknown>(x)`).

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::item::TypeParamDef;
use crate::op_field_types::OpFieldTypes;
use crate::symbol::SymbolInterner;
use crate::{Step, Symbol, Type, TypeId, TypeInterner};

/// Why a type argument is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum UnresolvedTypeArgument {
    /// The compiler wrote this use of the item (a property setter, a test
    /// fixture, an evaluated helper); the source has none to instantiate.
    SynthesizedUse,
    /// The compiler added this parameter to the item (an implicit parameter for
    /// `any`, a part of a callable view); the source has none to instantiate.
    SynthesizedParameter,
    /// The source instantiates another signature than the item lowered here: an
    /// overload, whose parameters are not the implementation's.
    OtherSignature,
    /// A parameter of the source names it and none of the lowered item does:
    /// `payloadOf<T>(reply: Reply & Branded<T>)` takes an object whose brand
    /// nothing stores, so what the caller's type claims of it is not checked.
    DroppedByLowering,
    /// The checker resolved it to a type that has no spelling where it is used.
    NotSpelled,
    /// The checker's answer is `any`, which states nothing.
    AnyType,
    /// The checker gave no instantiation for this use.
    NotInstantiated,
    /// The frontend does not ask its checker about this kind of use.
    NotAsked,
}

impl UnresolvedTypeArgument {
    /// Every reason, in declaration order.
    pub const ALL: [Self; 8] = [
        Self::SynthesizedUse,
        Self::SynthesizedParameter,
        Self::OtherSignature,
        Self::DroppedByLowering,
        Self::NotSpelled,
        Self::AnyType,
        Self::NotInstantiated,
        Self::NotAsked,
    ];

    /// The reason's name in reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SynthesizedUse => "synthesized-use",
            Self::SynthesizedParameter => "synthesized-parameter",
            Self::OtherSignature => "other-signature",
            Self::DroppedByLowering => "dropped-by-lowering",
            Self::NotSpelled => "not-spelled",
            Self::AnyType => "any-type",
            Self::NotInstantiated => "not-instantiated",
            Self::NotAsked => "not-asked",
        }
    }
}

/// What one type parameter is at one use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[expect(
    variant_size_differences,
    reason = "a type id beside a one-byte reason, eight bytes in all: nothing to box"
)]
pub enum TypeArgumentValue {
    /// The type the source's checker resolved, explicit or inferred.
    Resolved(TypeId),
    /// Nobody could state it.
    Unresolved(UnresolvedTypeArgument),
}

/// One type parameter of the item, and what it is at this use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TypeArgument {
    /// The parameter, by its declared name.
    pub param: Symbol,
    /// What it is.
    pub value: TypeArgumentValue,
}

/// The type arguments of one use of an item.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TypeArguments {
    /// One entry per type parameter the item declares, in that order; empty for
    /// an item that declares none.
    Each(Vec<TypeArgument>),
    /// No parameter is known, all for one reason. It says nothing about whether
    /// the item is generic, so a use of an item that is not lowered yet can
    /// state it.
    Unresolved(UnresolvedTypeArgument),
}

impl TypeArguments {
    /// The arguments of a use the compiler wrote.
    pub const SYNTHESIZED_USE: Self = Self::Unresolved(UnresolvedTypeArgument::SynthesizedUse);
    /// The arguments of a use the frontend does not ask its checker about.
    pub const NOT_ASKED: Self = Self::Unresolved(UnresolvedTypeArgument::NotAsked);

    /// The arguments of a use where each parameter has the type beside it.
    #[must_use]
    pub fn resolved(binding: &[(Symbol, TypeId)]) -> Self {
        let argument = |&(param, ty): &(Symbol, TypeId)| TypeArgument {
            param,
            value: TypeArgumentValue::Resolved(ty),
        };
        Self::Each(binding.iter().map(argument).collect())
    }

    /// What the parameter `param` is at this use; `None` when the item does not
    /// declare it.
    #[must_use]
    pub fn of(&self, param: Symbol) -> Option<TypeArgumentValue> {
        match self {
            Self::Each(arguments) => arguments
                .iter()
                .find(|argument| argument.param == param)
                .map(|argument| argument.value),
            Self::Unresolved(reason) => Some(TypeArgumentValue::Unresolved(*reason)),
        }
    }

    /// These arguments for an item declaring `params`: one entry per parameter, in
    /// its order. The source names its arguments by the parameters it declares,
    /// as they are spelled: a parameter's symbol says which item declares it,
    /// which a use of the item does not know. A parameter the compiler added is
    /// never one the source names, however it is spelled; any other the source
    /// does not name is another signature's.
    #[must_use]
    pub fn for_params(
        &self,
        params: &[TypeParamDef],
        types: &TypeInterner,
        symbols: &SymbolInterner,
    ) -> Self {
        let named = |param: Symbol| match self {
            Self::Each(arguments) => arguments
                .iter()
                .find(|argument| {
                    argument.param == param || symbols.get(argument.param) == symbols.get(param)
                })
                .map(|argument| argument.value),
            Self::Unresolved(_) => None,
        };
        let parts = params.iter().filter_map(|param| param.callable_view).fold(
            HashSet::new(),
            |mut found, view| {
                add_type_params(types, view, &mut found);
                found
            },
        );
        Self::Each(
            params
                .iter()
                .map(|param| {
                    let added = param.implicit_param.is_some() || parts.contains(&param.name);
                    let value = if added {
                        TypeArgumentValue::Unresolved(UnresolvedTypeArgument::SynthesizedParameter)
                    } else {
                        named(param.name).unwrap_or(TypeArgumentValue::Unresolved(match self {
                            Self::Unresolved(reason) => *reason,
                            Self::Each(_) => UnresolvedTypeArgument::OtherSignature,
                        }))
                    };
                    TypeArgument {
                        param: param.name,
                        value: match value {
                            TypeArgumentValue::Resolved(ty) => {
                                TypeArgumentValue::Resolved(types.settled(ty))
                            }
                            TypeArgumentValue::Unresolved(_) => value,
                        },
                    }
                })
                .collect(),
        )
    }

    /// Rewrite every type these arguments name.
    pub fn map(&mut self, mut map: impl FnMut(TypeId) -> TypeId) {
        if let Self::Each(arguments) = self {
            for argument in arguments {
                if let TypeArgumentValue::Resolved(ty) = &mut argument.value {
                    *ty = map(*ty);
                }
            }
        }
    }

    /// The types these arguments name.
    pub fn types(&self) -> impl Iterator<Item = TypeId> + '_ {
        let arguments: &[TypeArgument] = match self {
            Self::Each(arguments) => arguments,
            Self::Unresolved(_) => &[],
        };
        arguments
            .iter()
            .filter_map(|argument| match argument.value {
                TypeArgumentValue::Resolved(ty) => Some(ty),
                TypeArgumentValue::Unresolved(_) => None,
            })
    }

    /// Whether these are arguments of an item declaring `params`: one entry per
    /// parameter, in order. Where no argument is known, none may be declared.
    #[must_use]
    pub fn fit(&self, params: &[TypeParamDef]) -> bool {
        match self {
            Self::Each(arguments) => arguments
                .iter()
                .map(|argument| argument.param)
                .eq(params.iter().map(|param| param.name)),
            Self::Unresolved(_) => params.is_empty(),
        }
    }
}

/// Add every type parameter `ty` mentions to `found`.
fn add_type_params(types: &TypeInterner, ty: TypeId, found: &mut HashSet<Symbol>) {
    types.for_each_part(ty, |_, kind| {
        if let Type::TypeParam { name } = kind {
            found.insert(*name);
        }
    });
}

/// `<#3 = type 12, #4 = other-signature>` for the parameters of a generic item;
/// nothing where there is none, or where it is not known whether there are any.
impl fmt::Display for TypeArguments {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Each(arguments) = self else {
            return Ok(());
        };
        for (index, argument) in arguments.iter().enumerate() {
            let open = if index == 0 { "<" } else { ", " };
            write!(formatter, "{open}#{} = ", argument.param.0)?;
            match argument.value {
                TypeArgumentValue::Resolved(ty) => {
                    write!(formatter, "type {}", ty.0)?;
                }
                TypeArgumentValue::Unresolved(reason) => formatter.write_str(reason.name())?,
            }
        }
        if arguments.is_empty() {
            Ok(())
        } else {
            formatter.write_str(">")
        }
    }
}

/// None: a type argument says what a parameter stands for, and no value is held
/// at it. What the program spells must not depend on it, so a pass over the
/// types of values does not see it; [`TypeArguments::map`] rewrites it.
impl OpFieldTypes for TypeArguments {
    fn visit_types(&self, _visit: &mut dyn FnMut(TypeId)) {}

    fn map_types(&mut self, _map: &mut dyn FnMut(TypeId) -> TypeId) {}
}

impl TypeInterner {
    /// Whether the parameter type `param` takes an argument of type `arg`,
    /// binding the callee's `type_params` it mentions: the same type once the
    /// binding is substituted.
    #[must_use]
    pub fn unify(
        &self,
        param: TypeId,
        arg: TypeId,
        type_params: &[Symbol],
        binding: &mut HashMap<Symbol, TypeId>,
    ) -> bool {
        !self.search_pairs((param, arg), |(param, arg), param_ty, arg_ty| {
            if let Type::TypeParam { name } = param_ty
                && type_params.contains(name)
            {
                return Step::found(*binding.entry(*name).or_insert(arg) != arg);
            }
            if param == arg {
                return Step::Past;
            }
            // The same constructor with the same non-type parts: compare the two
            // with every child type blanked out.
            let blank = |ty: &Type| ty.try_map_children(|_| Some(TypeId(0)));
            let is_alike = blank(param_ty) == blank(arg_ty)
                && param_ty.children().count() == arg_ty.children().count();
            Step::found_or_into(!is_alike)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{FileId, Span};

    /// A type parameter `name`, implicit when `added`.
    fn param(name: Symbol, added: bool) -> TypeParamDef {
        TypeParamDef {
            name,
            constraint: None,
            default: None,
            span: Span::new(FileId(0), 0, 0),
            implicit_param: added.then_some(0),
            callable_view: None,
        }
    }

    /// The source names a parameter by its spelling and in its signature's
    /// order; the callee's list has its own symbols, its own order, and a
    /// reason for each parameter the source has none for.
    #[test]
    fn arguments_are_written_for_the_parameters_the_callee_declares() {
        let mut types = TypeInterner::default();
        let mut symbols = SymbolInterner::default();
        let [float, string] = [Type::Float, Type::String].map(|ty| types.intern(ty));
        let [said_t, said_u] = ["T", "U"].map(|name| symbols.intern(name));
        let [own_t, own_u, own_v, any] = [("t", "T"), ("u", "U"), ("v", "V"), ("a", "Any0")]
            .map(|(key, spelling)| symbols.intern_rendered(key, spelling));
        let resolved = |param, ty| TypeArgument {
            param,
            value: TypeArgumentValue::Resolved(ty),
        };
        let absent = |param, reason| TypeArgument {
            param,
            value: TypeArgumentValue::Unresolved(reason),
        };
        let params = [
            param(own_u, false),
            param(own_t, false),
            param(own_v, false),
            param(any, true),
        ];

        let said = TypeArguments::Each(vec![resolved(said_t, float), resolved(said_u, string)]);
        let aligned = said.for_params(&params, &types, &symbols);
        assert_eq!(
            aligned,
            TypeArguments::Each(vec![
                resolved(own_u, string),
                resolved(own_t, float),
                absent(own_v, UnresolvedTypeArgument::OtherSignature),
                absent(any, UnresolvedTypeArgument::SynthesizedParameter),
            ])
        );
        assert!(aligned.fit(&params) && !said.fit(&params));
        assert_eq!(aligned.for_params(&params, &types, &symbols), aligned);
        // A source parameter spelled like an added one answers for itself only.
        let said_any = TypeArguments::Each(vec![resolved(symbols.intern("Any0"), float)]);
        assert_eq!(
            said_any.for_params(&params, &types, &symbols).of(any),
            Some(TypeArgumentValue::Unresolved(
                UnresolvedTypeArgument::SynthesizedParameter
            ))
        );

        let unknown = TypeArguments::NOT_ASKED.for_params(&params[..1], &types, &symbols);
        assert_eq!(
            unknown.of(own_u),
            Some(TypeArgumentValue::Unresolved(
                UnresolvedTypeArgument::NotAsked
            ))
        );
    }
}
