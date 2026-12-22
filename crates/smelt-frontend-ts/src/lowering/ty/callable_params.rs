//! Callable-bounded type parameters, read as the function type they bound.
//!
//! # The rule
//!
//! A type parameter whose bound admits every argument list (`F extends
//! (...args: any[]) => R`) is read, inside its declaration, as the function
//! type `(...args: FArgs) => FRet`: `FArgs` is a fresh argument-list parameter
//! (Rule A of `docs/design/variadic-callable-generics.md`) and `FRet` a fresh
//! parameter standing for the bound's return where that return is a hole
//! (`any`, `unknown`, `void`, or a promise of one). A concrete return
//! (`=> boolean`) stays that type. Rule B of the design document.
//!
//! The parameter itself stays a type parameter: every annotation spelling `F`
//! still lowers to `F`, and its declaration keeps the bound as written. The
//! function type is its [`smelt_hir::TypeParamDef::callable_view`], and it is
//! what the scope reports as `F`'s constraint, the one accessor
//! (`ModuleBuilder::type_param_constraint_or_self`) every
//! site reading the callable shape of an `F` value goes through: a call
//! through it, a spread into it, `Parameters<F>`, `ReturnType<F>`, a function
//! expression cast `as F`.
//!
//! Codegen settles the pair per declaration (`argument_lists.rs` in
//! `smelt-codegen-rust`): lifted, every `F` becomes the function type and the
//! parts are Rust type parameters; dropped, the parts become what the bound
//! says (`FArgs` the erased rest list, `FRet` the bound's return), so the view
//! IS the bound again and the declaration is the program it was before.
//!
//! # Requirements
//!
//! - Behaviour: no operation changes meaning. A call through `F` runs the same
//!   callee on the same arguments.
//! - Type preservation: lifted, the argument list keeps each position's type
//!   and the return keeps the callback's own; dropped, every type is the one
//!   the bound gave.
//!
//! # Scope
//!
//! Only a function-like declaration with a body decomposes (a bodyless
//! overload signature shares its parameters with the implementation and
//! keeps the bound). A parameter keeps the plain reading when its bound has a
//! leading fixed parameter, names a sibling, or is a union; when it has a
//! default; when the declaration's argument list is opaque (`Parameters<F>`
//! outside a rest, a rest of it the body inspects); or when `F` is a member of
//! an intersection (`F & { cache: .. }`) or the argument of a generic type
//! other than `Parameters`/`ReturnType` (`DebouncedFunction<F>`): those need
//! a callable record representation.

use std::collections::HashSet;

use oxc::ast::ast::{TSIntersectionType, TSType, TSTypeName, TSTypeReference};
use oxc::ast_visit::{Visit, walk};
use smelt_hir::{FunctionType, Symbol, Type, TypeId};

use crate::lowering::ModuleBuilder;

/// Collects the type parameter names a signature or body spells where a
/// callable reading cannot follow: a member of an intersection, or the
/// argument of a generic type other than `Parameters` and `ReturnType`.
#[derive(Default)]
pub(in crate::lowering) struct OpaqueCallableUses {
    /// The names found so far.
    pub(in crate::lowering) names: HashSet<String>,
}

impl OpaqueCallableUses {
    /// Record `ty` when it is a bare reference to a name.
    fn record_bare(&mut self, ty: &TSType<'_>) {
        if let TSType::TSTypeReference(reference) = ty
            && reference.type_arguments.is_none()
            && let TSTypeName::IdentifierReference(name) = &reference.type_name
        {
            self.names.insert(name.name.to_string());
        }
    }
}

impl<'a> Visit<'a> for OpaqueCallableUses {
    fn visit_ts_type_reference(&mut self, it: &TSTypeReference<'a>) {
        let reads_callable_shape = matches!(
            &it.type_name,
            TSTypeName::IdentifierReference(name)
                if name.name == "Parameters" || name.name == "ReturnType"
        );
        if !reads_callable_shape && let Some(arguments) = &it.type_arguments {
            for argument in &arguments.params {
                self.record_bare(argument);
            }
        }
        walk::walk_ts_type_reference(self, it);
    }

    fn visit_ts_intersection_type(&mut self, it: &TSIntersectionType<'a>) {
        for member in &it.types {
            self.record_bare(member);
        }
        walk::walk_ts_intersection_type(self, it);
    }
}

/// The parts of a callable bound's function type that the view replaces.
struct CallableBound {
    /// The bound as lowered.
    function: FunctionType,
    /// How its return reads.
    returned: ReturnHole,
}

/// What a callable bound's return contributes to the view.
#[derive(Clone, Copy)]
enum ReturnHole {
    /// Any return (`any`, `unknown`, `void`): a fresh return parameter.
    Hole,
    /// A promise of any value: a promise of a fresh return parameter.
    PromiseOfHole,
    /// A concrete return every instantiation shares.
    Concrete,
}

/// The fresh parameters of one callable view, interned before the scope that
/// declares them is pushed.
#[derive(Clone, Copy)]
pub(in crate::lowering) struct CallableParts {
    /// The argument list, `FArgs`.
    pub(in crate::lowering) arguments: Symbol,
    /// The return, `FRet`.
    pub(in crate::lowering) returned: Symbol,
}

impl ModuleBuilder<'_> {
    /// Whether `bound` admits every argument list, so a parameter it bounds
    /// can be read as a function type (see the module docs).
    pub(in crate::lowering) fn is_callable_bound(&self, bound: TypeId) -> bool {
        self.callable_bound(bound).is_some()
    }

    /// The parts (`FArgs`, `FRet`) of the callable views of `type_params`, in
    /// declaration order: read off the parameter, so an overload signature
    /// sharing it with the implementation that declares the view names them
    /// too.
    pub(in crate::lowering) fn callable_view_parts(
        &self,
        type_params: &[smelt_hir::TypeParamDef],
    ) -> Vec<Symbol> {
        type_params
            .iter()
            .filter_map(|param| self.ctx.callable_view_type_params.get(&param.name))
            .flat_map(|(_, parts)| parts.iter().copied())
            .collect()
    }

    /// The function type a parameter bounded by `bound` is read as, built from
    /// `parts`, and whether its return parameter is used. `None` when the
    /// bound does not admit every argument list.
    pub(in crate::lowering) fn callable_view(
        &mut self,
        bound: TypeId,
        parts: CallableParts,
    ) -> Option<(TypeId, bool)> {
        let CallableBound {
            mut function,
            returned,
        } = self.callable_bound(bound)?;
        let types = &mut self.ctx.krate.types;
        let arguments = types.intern(Type::TypeParam {
            name: parts.arguments,
        });
        let return_param = types.intern(Type::TypeParam {
            name: parts.returned,
        });
        function.params = vec![arguments];
        let uses_return = match returned {
            ReturnHole::Hole => {
                function.return_ty = return_param;
                true
            }
            ReturnHole::PromiseOfHole => {
                function.return_ty = types.intern(Type::Future(return_param));
                true
            }
            ReturnHole::Concrete => false,
        };
        Some((types.intern(Type::Function(function)), uses_return))
    }

    /// The bound's function type and how its return reads, when `bound` is a
    /// function type taking any argument list (`(...args: any[])`, no leading
    /// parameter) whose return is a hole or mentions no type parameter.
    fn callable_bound(&self, bound: TypeId) -> Option<CallableBound> {
        let types = &self.ctx.krate.types;
        let Some(Type::Function(function)) = types.get(bound) else {
            return None;
        };
        let [rest] = function.params.as_slice() else {
            return None;
        };
        if function.rest != Some(0) || !function.mutable_params.is_empty() {
            return None;
        }
        let erased_list = matches!(
            types.get(*rest),
            Some(Type::List(element)) if matches!(types.get(*element), Some(Type::Unknown))
        );
        if !erased_list {
            return None;
        }
        let is_hole = |ty: TypeId| matches!(types.get(ty), Some(Type::Unknown | Type::None(_)));
        let returned = if is_hole(function.return_ty) {
            ReturnHole::Hole
        } else if let Some(Type::Future(inner)) = types.get(function.return_ty)
            && is_hole(*inner)
        {
            ReturnHole::PromiseOfHole
        } else if self.mentions_type_param_or_unknown(function.return_ty) {
            return None;
        } else {
            ReturnHole::Concrete
        };
        Some(CallableBound {
            function: function.clone(),
            returned,
        })
    }

    /// Whether `ty` mentions a type parameter or an erased type anywhere.
    fn mentions_type_param_or_unknown(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { .. } | Type::Mapped(_) | Type::Unknown) | None => true,
            Some(other) => other
                .children()
                .any(|child| self.mentions_type_param_or_unknown(child)),
        }
    }
}
