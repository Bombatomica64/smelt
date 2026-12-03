//! Callable-bounded function type parameters, decomposed into their
//! argument list and return.
//!
//! # The rule
//!
//! A function type parameter whose bound admits every callable
//! (`F extends (...args: any[]) => any`, `(...args: any) => Promise<any>`,
//! `(() => any) | ((...args: any[]) => void)`) is two type parameters in
//! disguise: the argument list `FArgs` and the return `FRet`. Inside its
//! declaration the name `F` resolves to `(...args: FArgs) => FRet`, and the
//! declaration lists `FArgs` and `FRet` in `F`'s place. `FArgs` is an
//! argument list (Rule A of `docs/design/variadic-callable-generics.md`), so
//! it lifts to a Rust tuple parameter; `Parameters<F>` and `ReturnType<F>`
//! read straight off the function type.
//!
//! The return is a fresh parameter where the bound's return is a hole
//! (`any`, `unknown`) or a promise of one (`Promise<any>` is
//! `Promise<FRet>`); a concrete return (`=> boolean`) stays that type. `void`
//! is a hole only where the caller sees the instantiated return (`F` named
//! bare in the return annotation, or `ReturnType<F>` in the signature): a
//! void-returning bound accepts a callback returning anything, but inside
//! the body a call through it is `void`, which is all `debounce`-style
//! wrappers ever observe.
//!
//! This is what the bound already says. The only operations TypeScript
//! grants on an `F` value are calling it and reading its callable shape, so
//! every use in the body is a use of the function type; and every call site
//! instantiates `F` at a function type, from which the two parameters bind
//! (`generic_call_inference.rs`).
//!
//! # Requirements
//!
//! - Behaviour: no operation changes. A call through `F` is a call through
//!   the function type, with the same callee and arguments.
//! - Type preservation: the argument list keeps each position's type and the
//!   return keeps the callback's own return, where the bound erased both.
//!
//! # Scope
//!
//! Only function-like declarations decompose (`push_function_type_parameter_scope`).
//! A bound with leading fixed parameters, a bound naming a sibling parameter,
//! a defaulted parameter, a parameter the signature intersects (`F & {
//! cache: .. }`, a callable record), or one whose argument list the body
//! inspects (`args.slice(0, n)`) keeps today's reading.

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{TSTypeParameter, TSTypeParameterDeclaration};
use smelt_hir::{FunctionType, Symbol, Type, TypeId, TypeParamDef};

use crate::lowering::ModuleBuilder;

/// What a declaration's signature does with its callable-bounded parameters,
/// read from the source before the parameters are decomposed.
#[derive(Default)]
pub(in crate::lowering) struct CallableUses {
    /// Parameters that are a member of an intersection (`F & { cache: .. }`):
    /// callable records, not decomposed.
    pub(in crate::lowering) intersected: HashSet<String>,
    /// Parameters whose instantiated return the caller sees: named bare in
    /// the return annotation (`once<F>(f: F): F`) or read as `ReturnType<F>`
    /// anywhere in the signature.
    pub(in crate::lowering) exposed_returns: HashSet<String>,
    /// Parameters whose argument list the body inspects (`args.slice(0, n)`
    /// over `...args: Parameters<F>`): an opaque tuple has no positions, so
    /// they keep today's reading.
    pub(in crate::lowering) inspected: HashSet<String>,
}

/// One callable-bounded parameter, decomposed.
#[derive(Clone, Debug)]
pub(in crate::lowering) struct DecomposedCallable {
    /// The function type the parameter's name resolves to.
    pub(in crate::lowering) function: TypeId,
    /// The argument-list parameter.
    pub(in crate::lowering) arguments: Symbol,
    /// The declarations listed in the parameter's place.
    pub(in crate::lowering) params: Vec<TypeParamDef>,
}

impl ModuleBuilder<'_> {
    /// The callable-bounded parameters of `params`, whose plainly lowered
    /// declarations are `defs`, keyed by source spelling, given what the
    /// signature does with them (`uses`). An intersected parameter (a callable
    /// record such as `F & { cache: .. }`) is not decomposed.
    pub(in crate::lowering) fn decomposed_callable_params(
        &mut self,
        params: &TSTypeParameterDeclaration<'_>,
        defs: &[TypeParamDef],
        uses: &CallableUses,
    ) -> HashMap<String, DecomposedCallable> {
        let mut decomposed = HashMap::new();
        for (param, def) in params.params.iter().zip(defs) {
            let name = param.name.name.as_str();
            if def.default.is_some()
                || uses.intersected.contains(name)
                || uses.inspected.contains(name)
            {
                continue;
            }
            let Some(constraint) = def.constraint else {
                continue;
            };
            let void_is_hole = uses.exposed_returns.contains(name);
            let Some(return_hole) = self.any_callable_bound(constraint, void_is_hole) else {
                continue;
            };
            let arguments = self.intern_decomposed_type_param(param, "Args");
            let arguments_ty = self.ctx.krate.types.intern(Type::TypeParam { name: arguments });
            let mut declared = vec![TypeParamDef {
                name: arguments,
                constraint: None,
                default: None,
                span: def.span,
                implicit_param: None,
            }];
            let return_ty = match return_hole {
                ReturnHole::Concrete(ty) => ty,
                ReturnHole::Hole | ReturnHole::PromiseOfHole => {
                    let returned = self.intern_decomposed_type_param(param, "Ret");
                    declared.push(TypeParamDef {
                        name: returned,
                        constraint: None,
                        default: None,
                        span: def.span,
                        implicit_param: None,
                    });
                    let returned = self.ctx.krate.types.intern(Type::TypeParam { name: returned });
                    if matches!(return_hole, ReturnHole::PromiseOfHole) {
                        self.ctx.krate.types.intern(Type::Future(returned))
                    } else {
                        returned
                    }
                }
            };
            let function = self.ctx.krate.types.intern(Type::Function(FunctionType {
                params: vec![arguments_ty],
                rest: Some(0),
                required_params: Some(0),
                mutable_params: Vec::new(),
                return_ty,
                is_async: false,
                may_throw: false,
            }));
            decomposed.insert(
                param.name.name.to_string(),
                DecomposedCallable {
                    function,
                    arguments,
                    params: declared,
                },
            );
        }
        decomposed
    }

    /// What the return of `bound` contributes when `bound` admits every
    /// callable: a function type (or a union of function types) one of whose
    /// members takes any argument list (`(...args: any[])`, no leading
    /// parameter). `None` for any other bound.
    fn any_callable_bound(&self, bound: TypeId, void_is_hole: bool) -> Option<ReturnHole> {
        let members = match self.ctx.krate.types.get(bound)? {
            Type::Union(members) => members.clone(),
            _ => vec![bound],
        };
        let mut any_arguments = false;
        let mut hole = None;
        for member in members {
            let Some(Type::Function(function)) = self.ctx.krate.types.get(member) else {
                return None;
            };
            if function.is_async || !function.mutable_params.is_empty() {
                return None;
            }
            if function.rest == Some(0) && function.params.len() == 1 {
                let erased_list = matches!(
                    self.ctx.krate.types.get(function.params[0]),
                    Some(Type::List(element))
                        if matches!(self.ctx.krate.types.get(*element), Some(Type::Unknown))
                );
                if !erased_list {
                    return None;
                }
                any_arguments = true;
            } else if !function.params.is_empty() || function.rest.is_some() {
                return None;
            }
            let member_hole = self.return_hole(function.return_ty, void_is_hole)?;
            hole = Some(match (hole, member_hole) {
                (None, next) => next,
                (Some(ReturnHole::Concrete(left)), ReturnHole::Concrete(right)) if left == right => {
                    ReturnHole::Concrete(left)
                }
                // Members disagreeing on a concrete return, or any member with
                // a hole: the bound admits every return.
                _ => ReturnHole::Hole,
            });
        }
        if !any_arguments {
            return None;
        }
        hole
    }

    /// How a bound's return reads: a hole, a promise of a hole, or a concrete
    /// type that mentions no type parameter. `None` for a return the rule
    /// does not decompose (one naming a sibling parameter).
    ///
    /// `void` is a hole only when `void_is_hole`: the caller sees the
    /// instantiated return (the declaration hands `F` back, or reads
    /// `ReturnType<F>`). Otherwise a call through `F` in the body is `void`,
    /// as TypeScript types it there, and nothing outside observes more.
    fn return_hole(&self, return_ty: TypeId, void_is_hole: bool) -> Option<ReturnHole> {
        let is_hole = |ty: Option<&Type>| match ty {
            Some(Type::Unknown) => true,
            Some(Type::None) => void_is_hole,
            _ => false,
        };
        let kind = self.ctx.krate.types.get(return_ty)?;
        if is_hole(Some(kind)) {
            return Some(ReturnHole::Hole);
        }
        match kind {
            Type::Future(inner) if is_hole(self.ctx.krate.types.get(*inner)) => {
                Some(ReturnHole::PromiseOfHole)
            }
            _ if self.mentions_type_param_or_unknown(return_ty) => None,
            _ => Some(ReturnHole::Concrete(return_ty)),
        }
    }

    /// Whether `ty` mentions a type parameter or an erased type anywhere.
    fn mentions_type_param_or_unknown(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { .. } | Type::Unknown) | None => true,
            Some(other) => other
                .children()
                .any(|child| self.mentions_type_param_or_unknown(child)),
        }
    }

    /// The identity of one decomposed part of the declared parameter
    /// `param`: rendered `{param}{suffix}` (`FArgs`), keyed by the parameter's
    /// own identity so it is never shared with another declaration's.
    fn intern_decomposed_type_param(&mut self, param: &TSTypeParameter<'_>, suffix: &str) -> Symbol {
        let declared = self.intern_declared_type_param(param);
        let spelling = format!("{}{suffix}", param.name.name.as_str());
        let key = format!("{declared:?}\u{1f}{suffix}");
        let name = self.ctx.krate.symbols.intern_rendered(&key, &spelling);
        self.ctx.krate.names.record(name, &spelling);
        name
    }
}

/// What a callable bound's return contributes to the decomposition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReturnHole {
    /// Any return (`any`, `unknown`, `void`): a fresh return parameter.
    Hole,
    /// `Promise<any>`: a promise of a fresh return parameter.
    PromiseOfHole,
    /// A concrete return every instantiation shares.
    Concrete(TypeId),
}
