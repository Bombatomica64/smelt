//! Lowering of one call signature (`(x: T): R` / `<K extends C>(k: K): R`)
//! declared inside an interface or an object type literal.
//!
//! A call signature describes how a *value* of the surrounding type is called.
//! Smelt stores that value in the callable-interface struct's `__smelt_call`
//! slot, and a stored callable is a Rust `Rc<dyn Fn(..)>`: a trait object
//! cannot be generic over its own parameters. So a generic call signature is
//! lowered the way a hand-written port would store it — each of the
//! signature's OWN type parameters that has a constraint resolves to that
//! constraint (`<K extends string>(key: K): K` is stored as `Fn(String) ->
//! String`). This is the rule `push_closure_type_parameter_scope` implements
//! for every callable stored as a trait object: generic arrow closures and generic
//! function-type annotations follow it too, so a slot and the closure stored
//! into it agree on one concrete signature.
//!
//! An UNCONSTRAINED own parameter (`<T>(value: T): T`) has no single Rust type
//! to stand for it, so it stays a [`Type::TypeParam`]; codegen renders a free
//! parameter as the tagged runtime value, which is the genuine boundary for a
//! value callable at every type. Scoping the parameters at all is also what
//! stops `K` from resolving to an undeclared nominal type named `K`, which is
//! what it did before this module existed.
//!
//! # Overload sets
//!
//! An interface may declare several call signatures. When they all return the
//! same type, a hand-written port stores ONE closure whose parameters accept
//! every overload's arguments — exactly what the TypeScript implementation
//! signature does (`set: Setter = (key: string, value: number | string) => …`
//! behind `(key: string, value: number): void; (key: string, value: string):
//! void`). [`ModuleBuilder::merged_overload_call_signature`] builds that
//! signature position by position: a position's type is the union of the
//! overloads' types there, and it is optional when any overload makes it
//! optional or omits it. Overloads whose RESULT differs cannot share one
//! concrete signature — which result a call yields is decided by its runtime
//! arguments — so they keep the erased variadic slot
//! (`overloaded_call_signature_slot_type`).

use crate::lowering::erasure::NotNewErasure;
use oxc::ast::ast::TSCallSignatureDeclaration;
use smelt_hir::{ErasureReason, FunctionType, Type, TypeId};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;

/// The lowered pieces of a call signature: parameter types, the index of a
/// trailing rest parameter, and the return type.
type CallSignatureParts = (Vec<TypeId>, Option<usize>, TypeId);

impl ModuleBuilder<'_> {
    /// Lower one call signature to the [`FunctionType`] its callable slot stores.
    ///
    /// Parameters without an annotation (and a missing return annotation) are
    /// `unknown`, matching TypeScript's implicit `any`. An optional parameter
    /// keeps the `Optional<T>` ABI so under-application can pass a typed
    /// `None`, and a trailing rest parameter keeps its index so the runtime
    /// arity survives. See the module docs for how the signature's own type
    /// parameters are treated.
    pub(in crate::lowering) fn call_signature_to_hir(
        &mut self,
        signature: &TSCallSignatureDeclaration<'_>,
    ) -> Result<FunctionType, SmeltError> {
        // The signature's own parameters resolve to their constraints while it
        // is lowered; see the module docs.
        self.push_closure_type_parameter_scope(signature.type_parameters.as_deref())?;
        let lowered = self.call_signature_parts_to_hir(signature);
        self.pop_type_parameter_scope();
        let (params, rest, return_ty) = lowered?;
        let required_params = Self::formal_parameters_required_count(&signature.params);
        Ok(FunctionType {
            mutable_params: self.mutable_params_from_returned_tuple_state(&params, return_ty),
            params,
            rest,
            required_params: Some(required_params),
            return_ty,
            is_async: matches!(self.ctx.krate.types.get(return_ty), Some(Type::Future(_))),
            may_throw: false,
        })
    }

    /// Lower a call signature's parameter list and return type, in the scope
    /// of its own type parameters (pushed by [`Self::call_signature_to_hir`]).
    fn call_signature_parts_to_hir(
        &mut self,
        signature: &TSCallSignatureDeclaration<'_>,
    ) -> Result<CallSignatureParts, SmeltError> {
        let return_ty = signature
            .return_type
            .as_ref()
            .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
            .transpose()?
            .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
        let mut params = Vec::new();
        for param in &signature.params.items {
            let ty = param
                .type_annotation
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?
                .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
            let ty = if param.optional {
                self.ctx
                    .krate
                    .types
                    .intern(Type::Optional(ty, smelt_hir::Absence::Undefined))
            } else {
                ty
            };
            params.push(ty);
        }
        // A trailing rest parameter keeps its index so the signature's runtime
        // arity survives instead of the rest slot becoming a fixed array.
        let rest_index = if let Some(rest) = &signature.params.rest {
            let rest_ty = rest
                .type_annotation
                .as_ref()
                .map(|annotation| self.function_type_rest_param_to_hir(&annotation.type_annotation))
                .transpose()?
                .ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(rest.span.start, rest.span.end),
                        "call signature rest parameters require explicit array types",
                    )
                })?;
            self.push_rest_param_type(&mut params, rest_ty)?
        } else {
            None
        };
        Ok((params, rest_index, return_ty))
    }

    /// Merge an overload set into the single concrete signature that accepts
    /// every overload's arguments, when the overloads share one result.
    ///
    /// Returns `None` — keep the erased slot — when there are fewer than two
    /// signatures, when their `async`-ness differs, or when their results do
    /// not merge ([`Self::merged_overload_return`]). Otherwise the merged
    /// signature is built in two parts. Write `R` for the LATEST index at
    /// which some overload has a rest parameter, and "an overload's type at
    /// `i`" for its fixed parameter there or, at or past its rest index, its
    /// rest list's element:
    ///
    /// - **Fixed positions** `0..R` (every position, when no overload has a
    ///   rest parameter) take the union of the overloads' types there
    ///   ([`Self::merged_overload_param`]), optional when some overload can
    ///   be called without it.
    /// - **The rest slot** at `R` takes every overload's types at every index
    ///   `>= R` ([`Self::merged_overload_rest_element`]).
    ///
    /// The merged signature requires only the arguments EVERY overload
    /// requires.
    ///
    /// Behavioural requirement: a call that one overload accepts is accepted
    /// by the merged signature with every argument in the same place. An
    /// argument at `i < R` lands in merged position `i`, whose type contains
    /// that overload's type at `i`; an argument at `i >= R` lands in the
    /// merged rest list, whose element contains that overload's type at `i`.
    /// The merged signature requires at most as many arguments as the
    /// overload, and its rest slot (when there is one) takes any number past
    /// `R`. The stored implementation is the one function TypeScript calls for
    /// every overload, so it receives the same argument list either way.
    /// Taking the LATEST rest index keeps each position as narrow as the
    /// overloads allow: `(...handlers: H[])` with `(path: string, ...handlers:
    /// H[])` merges to `(arg0?: string | H, ...handlers: H[])`, the
    /// implementation signature a hand port writes, not to
    /// `(...args: (string | H)[])`, which would also accept a path where no
    /// overload takes one.
    ///
    /// Type-preservation requirement: no position or result is erased that
    /// some overload did not already declare `unknown`; a position the
    /// overloads disagree on keeps a union of their types.
    pub(in crate::lowering) fn merged_overload_call_signature(
        &mut self,
        signatures: &[FunctionType],
    ) -> Option<FunctionType> {
        let (first, rest) = signatures.split_first()?;
        if rest.is_empty()
            || rest
                .iter()
                .any(|signature| signature.is_async != first.is_async)
        {
            return None;
        }
        let return_ty = self.merged_overload_return(
            &signatures
                .iter()
                .map(|signature| signature.return_ty)
                .collect::<Vec<_>>(),
        )?;
        let rest_start = signatures.iter().filter_map(|signature| signature.rest).max();
        let fixed_arity = match rest_start {
            Some(rest_start) => rest_start,
            None => signatures
                .iter()
                .map(|signature| signature.params.len())
                .max()?,
        };
        let mut params = (0..fixed_arity)
            .map(|index| self.merged_overload_param(signatures, index))
            .collect::<Vec<_>>();
        if let Some(rest_start) = rest_start {
            let element = self.merged_overload_rest_element(signatures, rest_start)?;
            params.push(self.ctx.krate.types.intern(Type::List(element)));
        }
        let required_params = signatures
            .iter()
            .map(|signature| signature.required_params.unwrap_or(signature.params.len()))
            .chain(rest_start)
            .min();
        Some(FunctionType {
            mutable_params: self.mutable_params_from_returned_tuple_state(&params, return_ty),
            params,
            rest: rest_start,
            required_params,
            return_ty,
            is_async: first.is_async,
            may_throw: false,
        })
    }

    /// The one result an overload set's merged signature returns, or `None`
    /// when the overloads' results differ in a way a call's arguments decide.
    ///
    /// Results that are the same type merge to it. Results that are
    /// instances of the same class merge argument by argument: an argument
    /// the overloads agree on is kept, and a position where they disagree
    /// merges only when some overload already declares it `unknown`, which
    /// then stands for every overload's argument there (`unknown` is the type
    /// TypeScript assigns every other argument to). A position whose
    /// arguments are different known types (`Box<string>` against
    /// `Box<number>`) is a result the arguments select, so the set does not
    /// merge. Anything else that differs does not merge either.
    ///
    /// This is what lets a builder whose overloads differ only in type-level
    /// state (`Hono<E, S & ToSchema<..>, BasePath, CurrentPath>` against
    /// `Hono<E, S, BasePath, MergePath<..>>`, where Smelt already lowers the
    /// type-level arguments to `unknown`) return its class from one slot.
    /// Every overload's result converts into the merged one: when the class's
    /// Rust struct does not declare the position it is the same Rust type,
    /// and otherwise the ordinary class-instantiation conversion applies,
    /// into a position the overload set already declared `unknown`.
    fn merged_overload_return(&mut self, results: &[TypeId]) -> Option<TypeId> {
        let (&first, rest) = results.split_first()?;
        if rest.iter().all(|ty| *ty == first) {
            return Some(first);
        }
        // not a new erasure: a position merges to `unknown` only when an overload already declares it so
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(first).cloned() else {
            return None;
        };
        let mut arg_lists = vec![args];
        for ty in rest {
            match self.ctx.krate.types.get(*ty) {
                Some(Type::Class {
                    name: other,
                    args: other_args,
                }) if *other == name && other_args.len() == arg_lists[0].len() => {
                    arg_lists.push(other_args.clone());
                }
                _ => return None,
            }
        }
        let mut merged_args = Vec::with_capacity(arg_lists[0].len());
        for index in 0..arg_lists[0].len() {
            let column = arg_lists
                .iter()
                .map(|args| args[index])
                .collect::<Vec<_>>();
            let merged = if column.iter().all(|arg| *arg == column[0]) {
                column[0]
            } else if column.contains(&unknown) {
                unknown
            } else {
                self.merged_overload_return(&column)?
            };
            merged_args.push(merged);
        }
        Some(self.ctx.krate.types.intern(Type::Class {
            name,
            args: merged_args,
        }))
    }

    /// The element type of the merged rest slot that starts at `rest_start`:
    /// the merge of every type any overload accepts at an index
    /// `>= rest_start` — each fixed parameter there and each rest list's
    /// element (an overload whose rest index is earlier still accepts its
    /// element there). `None` when a rest parameter is not a list (a shape
    /// whose elements this cannot read).
    fn merged_overload_rest_element(
        &mut self,
        signatures: &[FunctionType],
        rest_start: usize,
    ) -> Option<TypeId> {
        let mut members = Vec::new();
        for signature in signatures {
            // An overload whose rest list began earlier contributes its
            // element even when it has no parameter at `rest_start` itself.
            if let Some(rest) = signature.rest
                && rest < rest_start
            {
                match signature.params.get(rest).map(|list| self.ctx.krate.types.get(*list)) {
                    Some(Some(Type::List(element))) => {
                        if !members.contains(element) {
                            members.push(*element);
                        }
                    }
                    _ => return None,
                }
                continue;
            }
            for (index, param) in signature.params.iter().enumerate().skip(rest_start) {
                let member = if signature.rest == Some(index) {
                    match self.ctx.krate.types.get(*param) {
                        Some(Type::List(element)) => *element,
                        _ => return None,
                    }
                } else {
                    match self.ctx.krate.types.get(*param) {
                        Some(Type::Optional(inner, _)) => *inner,
                        _ => *param,
                    }
                };
                if !members.contains(&member) {
                    members.push(member);
                }
            }
        }
        Some(self.merged_overload_members(members))
    }

    /// The union of the distinct `members` a merged position accepts: the
    /// single member when there is one, `unknown` when any member is.
    fn merged_overload_members(&mut self, members: Vec<TypeId>) -> TypeId {
        // `unknown | T` is `unknown` in TypeScript, so an overload that accepts
        // anything at this position makes the merged position accept anything.
        // not a new erasure: matching an overload arm that is already erased
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        match members.as_slice() {
            _ if members.contains(&unknown) => unknown,
            [single] => *single,
            _ => self.ctx.krate.types.intern(Type::Union(members)),
        }
    }

    /// The merged type of parameter `index` across an overload set.
    ///
    /// The distinct types the overloads declare at that position form a union
    /// (a single type when they agree, `unknown` when any of them is), in
    /// declaration order. The position is
    /// `Optional` when any overload spells it optional (`x?: T`, already
    /// lowered to `Optional<T>`), leaves it past its required count, or does
    /// not declare it at all — a call that matches that overload passes nothing
    /// there.
    fn merged_overload_param(&mut self, signatures: &[FunctionType], index: usize) -> TypeId {
        let mut members = Vec::new();
        let mut optional = false;
        for signature in signatures {
            // At or past an overload's rest index, the position is one
            // element of its rest list, which the call may leave out.
            if let Some(rest) = signature.rest
                && index >= rest
            {
                optional = true;
                let element = match signature.params.get(rest).map(|list| self.ctx.krate.types.get(*list)) {
                    Some(Some(Type::List(element))) => *element,
                    // not a new erasure: a rest slot of another shape is read as the erased list it is
                    _ => self.unknown_type(NotNewErasure::ErasedUpstream),
                };
                if !members.contains(&element) {
                    members.push(element);
                }
                continue;
            }
            let Some(param) = signature.params.get(index).copied() else {
                optional = true;
                continue;
            };
            if index >= signature.required_params.unwrap_or(signature.params.len()) {
                optional = true;
            }
            let param = match self.ctx.krate.types.get(param) {
                Some(Type::Optional(inner, _)) => {
                    optional = true;
                    *inner
                }
                _ => param,
            };
            if !members.contains(&param) {
                members.push(param);
            }
        }
        let merged = self.merged_overload_members(members);
        if optional {
            self.ctx
                .krate
                .types
                .intern(Type::Optional(merged, smelt_hir::Absence::Undefined))
        } else {
            merged
        }
    }
}
