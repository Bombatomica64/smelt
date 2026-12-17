//! Overload resolution: which declared signature of an overloaded function a
//! call reaches, and the types its arguments and result have there.
//!
//! TypeScript's checker decides it (`TsTypeFacts::overload_call`): the first
//! overload whose parameters accept the arguments, with its type parameters
//! inferred. Nothing here matches arguments against signatures.

use crate::lowering::ModuleBuilder;
use crate::{OverloadSignature, SmeltError};
use smelt_hir::{FunctionType, Type, TypeId};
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
            return Err(SmeltError::unsupported(
                self.span(span.start, span.end),
                format!("a call of the overloaded `{name}` needs the TypeScript checker's facts"),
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
        let mut slots = (0..call.arguments?)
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
        for (declared, resolved) in &slots {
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
        for bound in bindings.values_mut() {
            *bound = self.inferred_tuple_as_list(*bound, false);
            if self.type_mentions_void(*bound) {
                return None;
            }
        }
        // The declared type keeps the names its source gives it (an alias, an
        // interface), so it is preferred wherever the bindings close it.
        let mut types = Vec::with_capacity(slots.len());
        for ((declared, _), spelled) in slots.iter().zip(spelled) {
            let bound = self.substitute_type_params(*declared, &bindings);
            let closed = !self.type_holds_erased_part(bound)
                && !self.mentions_type_params(bound, &overload.type_params);
            types.push(if closed { bound } else { spelled? });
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
            .get(signature.parameters[last].ty)?
            .kind
        {
            TsTypeKind::Array { element, .. } => Some(*element),
            TsTypeKind::Tuple { elements, .. } => Some(elements.get(index - last)?.ty),
            _ => None,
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
                    matches!(self.ctx.krate.types.get(*arm), Some(Type::TypeParam { .. }))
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
            _ if self.same_shape(declared, actual) => {
                for (declared, actual) in declared_ty.children().zip(actual_ty.children()) {
                    self.collect_instance_bindings(declared, actual, bindings);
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

    /// Keep an implementation's dynamic-arity function return over an overload's
    /// fixed-arity claim about it.
    ///
    /// TypeScript overloads are a *caller-side* argument-checking device: the
    /// value a call produces is whatever the single implementation body
    /// returns. When that body returns a variadic callable (`(...args) => R`)
    /// while the matched overload declares a fixed-arity result
    /// (`(t2: T2, t3: T3) => R`), adopting the overload's type forces codegen to
    /// materialize a fixed-arity Rust closure around a dynamic-arity runtime
    /// value. That adapter is lossy in two ways no later pass can undo: calls
    /// carrying more arguments than the declared arity silently drop the
    /// surplus, and `Function.length` answers the declared parameter count
    /// instead of the callable's own (0 for a rest-only function).
    ///
    /// So when the implementation's return type is a variadic function and the
    /// overload's fixed-arity replacement carries *no static information beyond
    /// its arity* — every parameter and the return type erased to `unknown` —
    /// the implementation's representation wins: the trade is a real runtime
    /// arity for an unenforceable claim about one. An overload that genuinely
    /// refines the shape (concrete parameter or return types, a curried
    /// interface, a non-function return) still wins, so this never costs
    /// precision that the declaration actually supplied.
    pub(in crate::lowering) fn representable_overload_return_ty(
        &mut self,
        implementation_return_ty: TypeId,
        overload_return_ty: TypeId,
    ) -> TypeId {
        if implementation_return_ty == overload_return_ty {
            return overload_return_ty;
        }
        // The callee's LOWERED return is what its Rust body actually produces.
        // When that can be absent -- an `Option<T>`, or an erased value that may
        // carry `undefined` -- and the declared overload return cannot, the
        // declaration is a lie about a value the call site will observe. Keeping
        // the declared type there makes the emitter insert a coercion that
        // MANUFACTURES a value for absence (`map_or(Default::default(), ..)` for
        // an `Option`, a JS `ToNumber` whose nullish arm is `f64::NAN` for an
        // erased one) and then const-folds `result === undefined` to `false`.
        // The presence information wins, exactly as it already does below for a
        // callee that lowers to the fully-erased function shape.
        if self.lowered_return_admits_absence(implementation_return_ty, overload_return_ty) {
            // The lowered return is the implementation's own GENERIC return
            // (`T | undefined` for remeda/es-toolkit `maxBy<T>`), so it is
            // instantiated at the call site's evidence, which the selected
            // overload's instantiated return carries (`T = number`): matching
            // the two binds the implementation's parameters. Returning it
            // unsubstituted typed the call `Optional<T>`, which erased the
            // result the backend had just monomorphized (`Option<f64>` read
            // back as `Option<SmeltUnknown>`).
            let mut bindings = HashMap::new();
            if self.bind_return_through_absence(
                implementation_return_ty,
                overload_return_ty,
                &mut bindings,
            ) && !bindings.is_empty()
            {
                return self.substitute_type_params(implementation_return_ty, &bindings);
            }
            return implementation_return_ty;
        }
        let (
            Some(Type::Function(implementation_function)),
            Some(Type::Function(overload_function)),
        ) = (
            self.ctx.krate.types.get(implementation_return_ty),
            self.ctx.krate.types.get(overload_return_ty),
        )
        else {
            return overload_return_ty;
        };
        if implementation_function.rest.is_some()
            && overload_function.rest.is_none()
            && self.function_type_is_bare_erased_shape(overload_function)
        {
            return implementation_return_ty;
        }
        overload_return_ty
    }

    /// Bind the implementation's return type parameters from the overload's
    /// instantiated return, looking through the absence the implementation
    /// adds (`T | undefined` against `number` binds `T = number`) and through
    /// the wrappers `lowered_return_admits_absence` walks.
    fn bind_return_through_absence(
        &mut self,
        lowered: TypeId,
        declared: TypeId,
        bindings: &mut HashMap<smelt_hir::Symbol, TypeId>,
    ) -> bool {
        match (
            self.ctx.krate.types.get(lowered).cloned(),
            self.ctx.krate.types.get(declared).cloned(),
        ) {
            (Some(Type::Future(lowered_inner)), Some(Type::Future(declared_inner)))
            | (Some(Type::List(lowered_inner)), Some(Type::List(declared_inner))) => {
                self.bind_return_through_absence(lowered_inner, declared_inner, bindings)
            }
            (Some(Type::Optional(lowered_inner, _)), Some(declared_kind))
                if !matches!(declared_kind, Type::Optional(..)) =>
            {
                self.infer_overload_type(lowered_inner, declared, bindings)
            }
            _ => self.infer_overload_type(lowered, declared, bindings),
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
    fn lowered_return_admits_absence(&self, lowered: TypeId, declared: TypeId) -> bool {
        let lowered_ty = self.ctx.krate.types.get(lowered);
        let declared_ty = self.ctx.krate.types.get(declared);
        match (lowered_ty, declared_ty) {
            (Some(Type::Future(lowered_inner)), Some(Type::Future(declared_inner)))
            | (Some(Type::List(lowered_inner)), Some(Type::List(declared_inner))) => {
                self.lowered_return_admits_absence(*lowered_inner, *declared_inner)
            }
            (Some(Type::Optional(..)), Some(declared_kind)) => !matches!(
                declared_kind,
                Type::Optional(..) | Type::Unknown | Type::None | Type::TypeParam { .. }
            ),
            _ => false,
        }
    }

    /// Whether a function type says nothing about its values beyond its arity.
    ///
    /// Every parameter and the return type is either `unknown` or a type
    /// parameter that overload instantiation left unbound — a slot the call
    /// site supplied no evidence for, which codegen renders as `SmeltUnknown`
    /// exactly like `unknown` itself. Such a signature constrains no argument
    /// and promises no result: it is a bare callable shape carrying only an
    /// arity.
    fn function_type_is_bare_erased_shape(&self, function: &FunctionType) -> bool {
        let carries_no_type = |ty: &TypeId| {
            matches!(
                self.ctx.krate.types.get(*ty),
                Some(Type::Unknown | Type::TypeParam { .. })
            )
        };
        function.params.iter().all(carries_no_type) && carries_no_type(&function.return_ty)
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
                Type::List(item) | Type::Set(item) | Type::Optional(item, _) | Type::Future(item),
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
                | Type::Never
                | Type::None,
            )
            | None => false,
        }
    }
}
