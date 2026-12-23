//! Overload resolution: which declared signature of an overloaded function a
//! call reaches, and the types its arguments and result have there.
//!
//! TypeScript's checker decides it (`TsTypeFacts::overload_call`): the first
//! overload whose parameters accept the arguments, with its type parameters
//! inferred. Nothing here matches arguments against signatures.

use crate::lowering::ModuleBuilder;
use crate::lowering::erasure::NotNewErasure;
use crate::{OverloadSignature, SmeltError};
use smelt_hir::{Type, TypeId};
use smelt_ts_model::{OverloadCall, TsTypeId, TsTypeKind};
use std::collections::HashMap;

impl ModuleBuilder<'_> {
    /// The declared overload of `name` the call at `span` resolved to; `None`
    /// when `name` has no overloads here or the checker resolved the call to
    /// another function.
    ///
    /// # Errors
    ///
    /// When `name` is overloaded and no checker facts cover this module.
    pub(in crate::lowering) fn resolved_overload(
        &self,
        name: &str,
        span: oxc::span::Span,
    ) -> Result<Option<OverloadSignature>, SmeltError> {
        let Some(overloads) = self
            .functions
            .overloads(name)
            .filter(|list| !list.is_empty())
        else {
            return Ok(None);
        };
        let Some(facts) = self.ts_facts else {
            return Err(SmeltError::checker_facts_required(
                self.span(span.start, span.end),
                name,
            ));
        };
        let call = facts.overload_call(&self.path, span.start, span.end);
        Ok(call.and_then(|call| {
            overloads
                .iter()
                .find(|overload| overload.declared_at == call.overload)
                .cloned()
        }))
    }

    /// `overload` as `call` instantiated it, one parameter per argument, with
    /// no type parameter left; `None` when this module cannot name a type in
    /// it, or it holds an erased one.
    pub(in crate::lowering) fn overload_at_call(
        &mut self,
        overload: &OverloadSignature,
        call: &OverloadCall,
    ) -> Option<OverloadSignature> {
        let arguments = call.arguments.as_ref()?;
        let mut slots = (0..arguments.len())
            .map(|index| {
                Some((
                    self.parameter_at(overload, index)?,
                    self.checker_parameter_at(call, index)?,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        slots.push((overload.return_ty, call.signature.return_type));
        let mut bindings = HashMap::new();
        let mut spelled = Vec::with_capacity(slots.len());
        for (index, (declared, resolved)) in slots.iter_mut().enumerate() {
            // A parameter declared as an open bound (`{}`, `unknown`, `{
            // toString(): string }`) takes any value the bound admits, and the
            // body only uses what the bound promises: it is instantiated at the
            // argument's own type, as a template is.
            // `null` and `undefined` are one absence in Rust, where the body
            // may tell them apart (`typeof null`): such an argument keeps the
            // bound.
            if let Some(&argument) = arguments.get(index)
                && !self.mentions_type_params(*declared, &overload.type_params)
                && self.checker_type_is_open_bound(*resolved)
                && !self.checker_type_is_absence(argument)
            {
                *resolved = argument;
                *declared = self.unknown_type(NotNewErasure::ErasedUpstream);
            }
            let (declared, resolved) = (&*declared, &*resolved);
            let open = self.mentions_type_params(*declared, &overload.type_params)
                || self.type_mentions_unknown(*declared);
            let ty = if open {
                self.checker_slot_type(*declared, *resolved)
            } else {
                Some(*declared)
            };
            if let Some(ty) = ty {
                self.collect_instance_bindings(*declared, ty, &mut bindings);
            }
            spelled.push(ty);
        }
        for name in overload.type_params.iter().map(|param| param.name) {
            if let Some(bound) = bindings.get(&name).copied() {
                let bound = self.inferred_tuple_as_list(bound, false);
                if self.type_mentions_void(bound) {
                    return None;
                }
                bindings.insert(name, bound);
            }
        }
        // The declared type keeps the names its source gives it (an alias, an
        // interface), so it is preferred wherever the bindings close it.
        let mut types = Vec::with_capacity(slots.len());
        for ((declared, _), checker_ty) in slots.iter().zip(spelled) {
            let bound = self.substitute_type_params(*declared, &bindings);
            let closed = !self.type_holds_erased_part(bound)
                && !self.mentions_type_params(bound, &overload.type_params);
            types.push(if closed { bound } else { checker_ty? });
        }
        let return_ty = types.pop()?;
        Some(OverloadSignature {
            type_params: Vec::new(),
            param_names: (0..types.len())
                .map(|index| overload.param_names.get(index).cloned().flatten())
                .collect(),
            params: types,
            rest: None,
            required_params: None,
            return_ty,
            deferred_return: None,
            bindings: bindings.into_iter().collect(),
            ..overload.clone()
        })
    }

    /// The declared type `overload` gives the argument at `index`.
    pub(in crate::lowering) fn parameter_at(
        &self,
        overload: &OverloadSignature,
        index: usize,
    ) -> Option<TypeId> {
        let Some(rest) = overload.rest.filter(|rest| index >= *rest) else {
            return overload.params.get(index).copied();
        };
        match self.ctx.krate.types.get(*overload.params.get(rest)?)? {
            Type::List(item) => Some(*item),
            Type::Tuple(items) => items.get(index - rest).copied(),
            _ => None,
        }
    }

    /// The checker's type for the parameter the argument at `index` reaches.
    fn checker_parameter_at(&self, call: &OverloadCall, index: usize) -> Option<TsTypeId> {
        let signature = &call.signature;
        let last = signature.parameters.len().checked_sub(1)?;
        if !signature.has_rest || index < last {
            return Some(signature.parameters.get(index)?.ty);
        }
        match &self
            .ts_facts?
            .types
            .get(signature.parameters.get(last)?.ty)?
            .kind
        {
            TsTypeKind::Array { element, .. } => Some(*element),
            TsTypeKind::Tuple { elements, .. } => Some(elements.get(index - last)?.ty),
            _ => None,
        }
    }

    /// Whether the checker type `id` is `null`, `undefined` or `void`.
    fn checker_type_is_absence(&self, id: TsTypeId) -> bool {
        self.ts_facts
            .and_then(|facts| facts.types.get(id))
            .is_some_and(|ty| {
                matches!(
                    ty.kind,
                    TsTypeKind::Null | TsTypeKind::Undefined | TsTypeKind::Void
                )
            })
    }

    /// Whether the checker type `id` is an open bound: `unknown`, `{}`, or an
    /// object type of methods only (`{ toString(): string }`), which many
    /// types satisfy and no value is created as.
    fn checker_type_is_open_bound(&self, id: TsTypeId) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let callable = |member: TsTypeId| {
            matches!(
                facts.types.get(member).map(|ty| &ty.kind),
                Some(TsTypeKind::Object(object))
                    if !object.call_signatures.is_empty() && object.properties.is_empty()
            )
        };
        match facts.types.get(id).map(|ty| &ty.kind) {
            Some(TsTypeKind::Unknown) => true,
            Some(TsTypeKind::Object(object)) => {
                object.call_signatures.is_empty()
                    && object.construct_signatures.is_empty()
                    && object.index_signatures.is_empty()
                    && object
                        .properties
                        .iter()
                        .all(|property| callable(property.ty))
            }
            _ => false,
        }
    }

    /// The checker type `resolved`, in HIR, for a slot declared `declared`.
    fn checker_slot_type(&mut self, declared: TypeId, resolved: TsTypeId) -> Option<TypeId> {
        let ty = self.checker_type_spelled(resolved)?;
        if self.type_mentions_unknown(ty) || self.type_mentions_never(ty) {
            return None;
        }
        Some(match self.ctx.krate.types.get(declared) {
            Some(Type::Tuple(_)) => ty,
            Some(Type::List(_)) => self.inferred_tuple_as_list(ty, true),
            _ => self.inferred_tuple_as_list(ty, false),
        })
    }

    /// `ty`, a type TypeScript inferred, with a tuple of one element type as
    /// the list of it; with `mixed`, a tuple of several as the list of their
    /// union.
    ///
    /// TypeScript infers the tuple of an array literal's elements for a
    /// parameter constrained to an array, where a port writes a list; and the
    /// union of the tuples such an array can be (`[] | [T] | [T, T]`) is a
    /// list too.
    pub(in crate::lowering) fn inferred_tuple_as_list(
        &mut self,
        ty: TypeId,
        mixed: bool,
    ) -> TypeId {
        let mut items = match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::Tuple(items)) => items,
            Some(Type::Union(arms)) => {
                let mut items = Vec::new();
                for arm in arms {
                    match self.ctx.krate.types.get(arm).cloned() {
                        Some(Type::Tuple(parts)) => items.extend(parts),
                        Some(Type::List(item)) => items.push(item),
                        _ => return ty,
                    }
                }
                items
            }
            _ => return ty,
        };
        items.sort_unstable_by_key(|item| item.0);
        items.dedup();
        let item = match items.as_slice() {
            [only] => *only,
            [_, ..] if mixed => self.ctx.krate.types.intern(Type::Union(items)),
            _ => return ty,
        };
        self.ctx.krate.types.intern(Type::List(item))
    }

    /// Record the type each type parameter of `declared` stands for in
    /// `actual`, the same type with its parameters substituted. A part whose
    /// shape the substitution changed (`T | string` at `T = string`) says
    /// nothing.
    pub(in crate::lowering) fn collect_instance_bindings(
        &mut self,
        declared: TypeId,
        actual: TypeId,
        bindings: &mut HashMap<smelt_hir::Symbol, TypeId>,
    ) {
        let (Some(declared_ty), Some(actual_ty)) = (
            self.ctx.krate.types.get(declared).cloned(),
            self.ctx.krate.types.get(actual).cloned(),
        ) else {
            return;
        };
        match declared_ty {
            Type::TypeParam { name } => {
                bindings.entry(name).or_insert(actual);
            }
            Type::Union(arms) => {
                let mut left = match actual_ty {
                    Type::Union(items) => items,
                    _ => vec![actual],
                };
                left.retain(|item| !arms.contains(item));
                let (bare, shaped): (Vec<_>, Vec<_>) = arms.into_iter().partition(|arm| {
                    matches!(
                        self.ctx.krate.types.get(*arm),
                        Some(Type::TypeParam { .. } | Type::Mapped(_))
                    )
                });
                for arm in shaped {
                    if let Some(index) = left.iter().position(|item| self.same_shape(arm, *item)) {
                        self.collect_instance_bindings(arm, left.remove(index), bindings);
                    }
                }
                let rest = match left.as_slice() {
                    [] => return,
                    [only] => *only,
                    _ => self.ctx.krate.types.intern(Type::Union(left)),
                };
                if let [param] = bare.as_slice() {
                    self.collect_instance_bindings(*param, rest, bindings);
                }
            }
            Type::Optional(inner, _) if !matches!(actual_ty, Type::Optional(..)) => {
                self.collect_instance_bindings(inner, actual, bindings);
            }
            // An argument list (`(...args: A) => R`) binds to the parameters it
            // stands for, as the tuple of them: `A` is `[x: number]` for
            // `(x: number) => number`.
            Type::Function(function)
                if let Some(index) = function.rest
                    && let Some(&list) = function.params.get(index)
                    && let Some(Type::TypeParam { name }) =
                        self.ctx.krate.types.get(list).cloned()
                    && let Type::Function(given) = &actual_ty
                    && given.rest.is_none()
                    && let Some(listed) = given.params.get(index..) =>
            {
                for (part, instance) in function.params.iter().zip(&given.params).take(index) {
                    self.collect_instance_bindings(*part, *instance, bindings);
                }
                let tuple = self.ctx.krate.types.intern(Type::Tuple(listed.to_vec()));
                bindings.entry(name).or_insert(tuple);
                self.collect_instance_bindings(function.return_ty, given.return_ty, bindings);
            }
            _ if self.same_shape(declared, actual) => {
                for (part, instance) in declared_ty.children().zip(actual_ty.children()) {
                    self.collect_instance_bindings(part, instance, bindings);
                }
            }
            _ => {}
        }
    }

    /// Whether two types are one constructor over as many parts.
    fn same_shape(&self, left: TypeId, right: TypeId) -> bool {
        match (
            self.ctx.krate.types.get(left),
            self.ctx.krate.types.get(right),
        ) {
            (Some(Type::Class { name, .. }), Some(Type::Class { name: other, .. }))
                if name != other =>
            {
                false
            }
            (Some(left), Some(right)) => {
                std::mem::discriminant(left) == std::mem::discriminant(right)
                    && left.children().count() == right.children().count()
            }
            _ => false,
        }
    }

    /// Whether the lowered return type can be absent where the declared
    /// overload return type cannot.
    ///
    /// Walks both types together through the wrappers that do not themselves
    /// decide presence (`Promise`/`Future`, `List`), and reports the first
    /// position where the lowered side admits absence and the declared side
    /// does not:
    ///
    /// lowered `Optional(T)` against a non-optional declaration — the callee
    /// returns `None` for some input, as `maxBy` does on an empty array.
    ///
    /// A declaration that is itself optional or erased asserts nothing extra,
    /// so it keeps winning; this only ever *removes* a claim the callee cannot
    /// honour.
    ///
    /// A lowered `Unknown` is deliberately NOT treated as absence here. The
    /// data-last / purry idiom writes the implementation as
    /// `f(...args: unknown[]): unknown` precisely so the overloads carry the
    /// contract, and there the declaration is the more truthful of the two.
    pub(in crate::lowering) fn lowered_return_admits_absence(
        &self,
        lowered: TypeId,
        declared: TypeId,
    ) -> bool {
        let lowered_ty = self.ctx.krate.types.get(lowered);
        let declared_ty = self.ctx.krate.types.get(declared);
        match (lowered_ty, declared_ty) {
            (Some(Type::Future(lowered_inner)), Some(Type::Future(declared_inner)))
            | (Some(Type::List(lowered_inner)), Some(Type::List(declared_inner))) => {
                self.lowered_return_admits_absence(*lowered_inner, *declared_inner)
            }
            (Some(Type::Optional(..)), Some(declared_kind)) => !matches!(
                declared_kind,
                Type::Optional(..)
                    | Type::Unknown
                    | Type::None(_)
                    | Type::TypeParam { .. }
                    | Type::Mapped(_)
            ),
            _ => false,
        }
    }

    /// Whether `claim` gives a callable that takes any arguments (`returned`)
    /// a fixed number of them, all erased, and an erased result.
    pub(in crate::lowering) fn claims_only_an_arity(
        &self,
        returned: TypeId,
        claim: TypeId,
    ) -> bool {
        let (Some(Type::Function(returned)), Some(Type::Function(claim))) = (
            self.ctx.krate.types.get(returned),
            self.ctx.krate.types.get(claim),
        ) else {
            return false;
        };
        returned.rest.is_some()
            && claim.rest.is_none()
            && claim.params.iter().chain([&claim.return_ty]).all(|ty| {
                matches!(
                    self.ctx.krate.types.get(*ty),
                    Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_))
                )
            })
    }

    /// Peel the wrappers that do not decide a return's identity, then report
    /// the type parameter the leaf names, if it is one.
    pub(in crate::lowering) fn return_leaf_type_param(
        &self,
        ty: TypeId,
    ) -> Option<smelt_hir::Symbol> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { name }) => Some(*name),
            Some(Type::Future(inner) | Type::Optional(inner, _)) => {
                self.return_leaf_type_param(*inner)
            }
            _ => None,
        }
    }

    /// Return whether a generic bound still depends on contextual type inference.
    ///
    /// TypeScript can select a data-last overload such as
    /// `<T, K extends Keys<T>>(key: K) => (data: T) => ...` before `T` is
    /// known; the later callable context provides it. Enforcing `K`'s bound
    /// while `T` is still present rejects valid curried calls.
    pub(in crate::lowering) fn overload_constraint_contains_unresolved_type_param(
        &self,
        constraint: TypeId,
    ) -> bool {
        match self.ctx.krate.types.get(constraint) {
            Some(Type::TypeParam { .. }) => true,
            Some(
                Type::List(item)
                | Type::Set(item)
                | Type::Optional(item, _)
                | Type::Future(item)
                | Type::Mapped(item),
            ) => self.overload_constraint_contains_unresolved_type_param(*item),
            Some(Type::Dict(key, value) | Type::JsMap(key, value)) => {
                self.overload_constraint_contains_unresolved_type_param(*key)
                    || self.overload_constraint_contains_unresolved_type_param(*value)
            }
            Some(Type::Tuple(items) | Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.overload_constraint_contains_unresolved_type_param(item)),
            Some(Type::Class { args, .. }) => args
                .iter()
                .copied()
                .any(|arg| self.overload_constraint_contains_unresolved_type_param(arg)),
            Some(Type::Function(function)) => {
                function
                    .params
                    .iter()
                    .copied()
                    .any(|param| self.overload_constraint_contains_unresolved_type_param(param))
                    || self.overload_constraint_contains_unresolved_type_param(function.return_ty)
            }
            Some(Type::Generator {
                yield_ty,
                return_ty,
                next_ty,
                ..
            }) => {
                self.overload_constraint_contains_unresolved_type_param(*yield_ty)
                    || self.overload_constraint_contains_unresolved_type_param(*return_ty)
                    || self.overload_constraint_contains_unresolved_type_param(*next_ty)
            }
            Some(Type::GeneratorResult {
                yield_ty,
                return_ty,
            }) => {
                self.overload_constraint_contains_unresolved_type_param(*yield_ty)
                    || self.overload_constraint_contains_unresolved_type_param(*return_ty)
            }
            // An indexed access that is still unevaluated depends on the call
            // by construction: evaluating it is what the call's bindings do.
            Some(Type::IndexedAccess { .. }) => true,
            Some(
                Type::Bool
                | Type::Int
                | Type::PyInt
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::Float
                | Type::String
                | Type::PyStr
                | Type::Symbol
                | Type::PropKey
                | Type::Unknown
                | Type::PyValue
                | Type::Never
                | Type::None(_),
            )
            | None => false,
        }
    }
}
