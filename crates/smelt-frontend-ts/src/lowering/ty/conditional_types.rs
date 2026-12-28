//! Which branch a conditional type takes at a type its parameters are bound to.
//!
//! ```ts
//! function attempt<R>(work: () => R): R extends Promise<any>
//!   ? Promise<[Error, undefined] | [undefined, Awaited<R>]>
//!   : [Error, undefined] | [undefined, R];
//! ```
//!
//! At the declaration `R` is open and the return is no one type. In the body
//! lowered at `R = number` (`decls/overload_bodies.rs`) `R` stands for
//! `number`, which is no `Promise`, and the return is the second branch.
//!
//! # Requirements
//!
//! - **Types.** A branch is taken only where TypeScript takes it. Smelt lowers
//!   `"a"` to `string`, so what a type extends is read from the source: a
//!   keyword, `Promise<..>`, an array or a function type of those. Anything
//!   else, and a type with a part not known here, leaves the test undecided and
//!   the type erased as before.
//! - A type parameter leaves the test undecided only where the answer depends on
//!   it: every `Promise<R>` extends `Promise<any>`, whatever `R` is.
//! - A union distributes over the test. It is decided where every arm gives the
//!   same answer.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{FormalParameters, TSConditionalType, TSType, TSTypeName, TSTypeReference};
use oxc::ast_visit::{Visit, walk};
use smelt_hir::{Type, TypeId};

/// The bare names given as type arguments, each with the name they are given
/// to: `Promise` and `R` in `Promise<R>`.
#[derive(Default)]
struct BareArguments(Vec<(String, String)>);

impl BareArguments {
    /// The name `ty` is, when it is nothing else.
    fn bare_name<'t>(ty: &'t TSType<'_>) -> Option<&'t str> {
        match ty {
            TSType::TSTypeReference(reference) if reference.type_arguments.is_none() => {
                match &reference.type_name {
                    TSTypeName::IdentifierReference(name) => Some(name.name.as_str()),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

impl<'a> Visit<'a> for BareArguments {
    fn visit_ts_type_reference(&mut self, it: &TSTypeReference<'a>) {
        if let TSTypeName::IdentifierReference(given_to) = &it.type_name
            && let Some(arguments) = &it.type_arguments
        {
            let names = arguments.params.iter().filter_map(Self::bare_name);
            self.0
                .extend(names.map(|name| (given_to.name.to_string(), name.to_owned())));
        }
        walk::walk_ts_type_reference(self, it);
    }
}

impl ModuleBuilder<'_> {
    /// Record the type parameters that a promise in `params` gives: `R` in
    /// `(work: () => Promise<R>)`. A promise never gives a promise, so
    /// `Awaited<R>` is `R`.
    pub(in crate::lowering) fn note_promised_params(&mut self, params: &FormalParameters<'_>) {
        if self.source_declares_type("Promise") {
            return;
        }
        let mut names = BareArguments::default();
        names.visit_formal_parameters(params);
        for (given_to, name) in names.0 {
            if !self.names_host(&given_to, "Promise") {
                continue;
            }
            let ty = self.types.param_type(&name);
            if let Some(Type::TypeParam { name: param }) =
                ty.and_then(|ty| self.ctx.krate.types.get(ty))
            {
                self.types.set_promised_param(*param);
            }
        }
    }

    /// The branch `conditional` takes, lowered; `None` when it is not decided
    /// here.
    pub(in crate::lowering) fn decided_conditional_type(
        &mut self,
        conditional: &TSConditionalType<'_>,
    ) -> Option<Result<TypeId, SmeltError>> {
        let records = self.ctx.krate.erasures.len();
        let checked = self.ts_type_to_hir(&conditional.check_type);
        self.ctx.krate.erasures.truncate(records);
        let checked = checked.ok()?;
        if self.type_holds_erased_part(checked) {
            return None;
        }
        let taken = if self.extends(checked, &conditional.extends_type)? {
            &conditional.true_type
        } else {
            &conditional.false_type
        };
        let before = self.ctx.krate.erasures.len();
        let lowered = self.ts_type_to_hir(taken);
        // A branch that is a type nothing declares says no more of the value
        // than the test does.
        if lowered.as_ref().is_ok_and(|ty| self.is_undeclared(*ty)) {
            self.ctx.krate.erasures.truncate(before);
            return None;
        }
        Some(lowered.map(|ty| match self.kept_return {
            Some((claimed, kept)) if claimed == ty => kept,
            _ => ty,
        }))
    }

    /// What `await` gives for a value of the source type `item`; `None` where
    /// it is not known here whether the value is a promise.
    pub(in crate::lowering) fn awaited_type(&mut self, item: &TSType<'_>) -> Option<TypeId> {
        let records = self.ctx.krate.erasures.len();
        let lowered = self.ts_type_to_hir(item).ok()?;
        let awaited = self.awaited(lowered);
        if awaited.is_none() {
            self.ctx.krate.erasures.truncate(records);
        }
        awaited
    }

    /// What `await` gives for a value of type `ty` ([`Self::awaited_type`]).
    fn awaited(&mut self, ty: TypeId) -> Option<TypeId> {
        let part = self.ctx.krate.types.get(ty)?.clone();
        match &part {
            // What a promise gives is no promise, so a type parameter in one is
            // what `await` gives.
            Type::Future(item)
                if matches!(
                    self.ctx.krate.types.get(*item),
                    Some(Type::TypeParam { .. })
                ) =>
            {
                Some(*item)
            }
            Type::Future(item) => self.awaited(*item),
            Type::TypeParam { name } => self.types.is_promised_param(*name).then_some(ty),
            Type::Optional(item, absence) => {
                let item = self.awaited(*item)?;
                let types = &mut self.ctx.krate.types;
                Some(smelt_hir::type_normalize::wrap_optional(
                    types, item, *absence,
                ))
            }
            Type::Union(arms) => {
                let arms = arms
                    .iter()
                    .map(|arm| self.awaited(*arm))
                    .collect::<Option<Vec<_>>>()?;
                Some(self.union_of_member_types(&arms))
            }
            _ => (self.is_or_is_apart(&part, false, Some("then")) == Some(false)).then_some(ty),
        }
    }

    /// Whether TypeScript says that `checked` extends `target`.
    fn extends(&mut self, checked: TypeId, target: &TSType<'_>) -> Option<bool> {
        let ty = self.ctx.krate.types.get(checked)?.clone();
        match (&ty, target) {
            (_, TSType::TSAnyKeyword(_) | TSType::TSUnknownKeyword(_)) => return Some(true),
            (Type::Union(arms), _) => return self.each_extends(arms, target),
            (Type::Optional(item, _), _) => {
                let absent = self.ctx.krate.types.intern(Type::UNDEFINED);
                return self.each_extends(&[*item, absent], target);
            }
            _ => {}
        }
        match target {
            TSType::TSStringKeyword(_) => {
                self.is_or_is_apart(&ty, matches!(ty, Type::String), None)
            }
            TSType::TSNumberKeyword(_) => self.is_or_is_apart(&ty, matches!(ty, Type::Float), None),
            TSType::TSBooleanKeyword(_) => self.is_or_is_apart(&ty, matches!(ty, Type::Bool), None),
            TSType::TSBigIntKeyword(_) => {
                self.is_or_is_apart(&ty, matches!(ty, Type::BigInt), None)
            }
            TSType::TSArrayType(array) => match &ty {
                Type::List(item) => self.extends(*item, &array.element_type),
                Type::Tuple(items) => self.each_extends(items, &array.element_type),
                _ => self.is_or_is_apart(&ty, false, Some("length")),
            },
            TSType::TSFunctionType(_) => match ty {
                Type::Function(_) => None,
                _ => self.is_or_is_apart(&ty, false, None),
            },
            TSType::TSTypeReference(reference) => {
                let [argument] = reference.type_arguments.as_ref()?.params.as_slice() else {
                    return None;
                };
                if !self.is_promise_type(target) {
                    return None;
                }
                match &ty {
                    Type::Future(item) => self.extends(*item, argument),
                    _ => self.is_or_is_apart(&ty, false, Some("then")),
                }
            }
            _ => None,
        }
    }

    /// Whether each of `arms` extends `target`, when they all do or none does.
    fn each_extends(&mut self, arms: &[TypeId], target: &TSType<'_>) -> Option<bool> {
        let (first, others) = arms.split_first()?;
        let answer = self.extends(*first, target)?;
        others
            .iter()
            .all(|arm| self.extends(*arm, target) == Some(answer))
            .then_some(answer)
    }

    /// Whether the source type `target` lowers to a promise.
    fn is_promise_type(&mut self, target: &TSType<'_>) -> bool {
        let records = self.ctx.krate.erasures.len();
        let lowered = self.ts_type_to_hir(target);
        self.ctx.krate.erasures.truncate(records);
        lowered.is_ok_and(|ty| matches!(self.ctx.krate.types.get(ty), Some(Type::Future(_))))
    }

    /// `Some(true)` when the type `ty` `is` of the kind asked for, and
    /// `Some(false)` when it is of another kind. An object is of another kind
    /// when it declares its properties and `member`, which every type of the
    /// kind has, is not one; `None` for a kind no object is of.
    fn is_or_is_apart(&mut self, ty: &Type, is: bool, member: Option<&str>) -> Option<bool> {
        if is {
            return Some(true);
        }
        match ty {
            Type::String
            | Type::Float
            | Type::Bool
            | Type::BigInt
            | Type::Symbol
            | Type::None(_)
            | Type::Function(_)
            | Type::Future(_)
            | Type::List(_)
            | Type::Tuple(_)
            | Type::Set(_)
            | Type::JsMap(..) => {
                // A string and a function have a `length`, and are no array.
                Some(false)
            }
            Type::Class { name, args } => {
                let fields = self.declared_property_names(*name, args.clone())?;
                match member {
                    Some(member) if fields.iter().any(|field| field == member) => None,
                    _ => Some(false),
                }
            }
            _ => None,
        }
    }
}
