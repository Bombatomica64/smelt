//! Overload resolution: which declared signature of an overloaded function a
//! call reaches, and the types its arguments and result have there.
//!
//! TypeScript's checker decides it (`TsTypeFacts::overload_call`): the first
//! overload whose parameters accept the arguments, with its type parameters
//! inferred. Nothing here matches arguments against signatures.

use crate::lowering::ModuleBuilder;
use crate::lowering::checker_types::argument_type;
use crate::lowering::erasure::NotNewErasure;
use crate::{CloserResults, OverloadSignature, SmeltError};
use smelt_hir::{Absence, FunctionType, ParameterList, Type, TypeId};
use smelt_ts_model::{Instantiation, OverloadCall, TsTypeId, TsTypeKind};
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
    /// it, or it holds an erased one. `instance` is what the checker inferred
    /// each of its type parameters as there.
    pub(in crate::lowering) fn overload_at_call(
        &mut self,
        overload: &OverloadSignature,
        call: &OverloadCall,
        instance: Option<&Instantiation>,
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
                // The `undefined` of a parameter a call may leave out is the
                // parameter's, not its type's: `T` is `string` in `value?: T |
                // ((i: number) => T)` given a string.
                let may_be_left_out = index < arguments.len()
                    && overload
                        .required_params
                        .is_some_and(|required| index >= required)
                    && !matches!(
                        self.ctx.krate.types.get(*declared),
                        Some(Type::Optional(..))
                    );
                let given = match self.ctx.krate.types.get(ty) {
                    Some(Type::Optional(given, Absence::Undefined)) if may_be_left_out => *given,
                    _ => ty,
                };
                self.collect_instance_bindings(*declared, given, &mut bindings);
            }
            spelled.push(ty);
        }
        self.bind_counted_lists(&overload.type_params, instance, &mut bindings);
        // No slot binds what only an open result names: the record a call returns
        // is another struct than the declared `{ kept: S[]; left: Exclude<T, S>[] }`.
        if overload.keeps_arity || overload.closer_results != CloserResults::None {
            self.bind_as_inferred(&overload.type_params, instance, &mut bindings);
        }
        for name in overload.type_params.iter().map(|param| param.name) {
            if let Some(bound) = bindings.get(&name).copied() {
                // A whole argument list is its positions, however many.
                let bound = if self.ctx.argument_list_type_params.contains(&name) {
                    bound
                } else {
                    self.inferred_tuple_as_list(bound, false)
                };
                if self.type_mentions_void(bound) {
                    return None;
                }
                bindings.insert(name, bound);
            }
        }
        let narrowed =
            self.read_at_dictionary_bounds(&overload.type_params, instance, &mut bindings);
        for ty in spelled.iter_mut().flatten() {
            if let Some(dictionary) = narrowed.get(ty) {
                *ty = *dictionary;
            }
        }
        // The declared type keeps the names its source gives it (an alias, an
        // interface), so it is preferred wherever the bindings close it.
        // A result keeps them only where the checker's says no more:
        // `Exclude<T, S>[]` is declared as the `T[]` it is while `T` is open,
        // and is `number[]` where `T` is `string | number` and `S` is `string`.
        let mut types = Vec::with_capacity(slots.len());
        for (index, ((declared, _), checker_ty)) in slots.iter().zip(spelled).enumerate() {
            let bound = self.substitute_type_params(*declared, &bindings);
            let closed = !self.type_holds_erased_part(bound)
                && !self.mentions_type_params(bound, &overload.type_params);
            let closest = checker_ty.filter(|resolved| {
                index >= arguments.len() && self.is_closer_type(*resolved, bound)
            });
            if index >= arguments.len()
                && overload.closer_results == CloserResults::Only
                && closest.is_none()
            {
                return None;
            }
            types.push(match closest {
                Some(resolved) => resolved,
                None if closed => bound,
                None => checker_ty?,
            });
        }
        let return_ty = types.pop()?;
        if overload.keeps_arity {
            let given = self.params_given(overload, arguments);
            let params = overload.params.iter();
            return Some(OverloadSignature {
                type_params: Vec::new(),
                params: params
                    .map(|param| self.substitute_type_params(*param, &bindings))
                    .collect(),
                return_ty,
                deferred_return: None,
                bindings: bindings.into_iter().collect(),
                given,
                ..overload.clone()
            });
        }
        // An argument written for an optional parameter is there, and can still
        // be `undefined` (`sum(values, undefined)`).
        let required = overload.required_params.unwrap_or(types.len());
        for (ty, &argument) in types.iter_mut().zip(arguments).skip(required) {
            if self.checker_type_admits_undefined(argument) {
                *ty = smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, *ty);
            }
        }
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

    /// Whether `ty` says more of a value than `wider` does: every value of it is
    /// one of `wider`, and not the other way round.
    fn is_closer_type(&mut self, ty: TypeId, wider: TypeId) -> bool {
        !self.type_holds_erased_part(ty)
            && self.accepts_by_structure(wider, ty, &mut Vec::new())
            && !self.accepts_by_structure(ty, wider, &mut Vec::new())
    }

    /// [`Self::type_accepts_all_of`], where one object type also accepts another
    /// that declares the same properties at types it accepts: `{ left: T[] }`
    /// and the `{ left: number[] }` it is at a call are two structs. A pair in
    /// `compared` is one a recursive type came back to.
    fn accepts_by_structure(
        &mut self,
        wide: TypeId,
        narrow: TypeId,
        compared: &mut Vec<(TypeId, TypeId)>,
    ) -> bool {
        if self.type_accepts_all_of(wide, narrow) || compared.contains(&(wide, narrow)) {
            return true;
        }
        compared.push((wide, narrow));
        let types = &self.ctx.krate.types;
        match (types.get(wide).cloned(), types.get(narrow).cloned()) {
            (Some(Type::List(wide_item)), Some(Type::List(narrow_item)))
            | (Some(Type::Set(wide_item)), Some(Type::Set(narrow_item)))
            | (Some(Type::Future(wide_item)), Some(Type::Future(narrow_item)))
            | (Some(Type::Optional(wide_item, _)), Some(Type::Optional(narrow_item, _))) => {
                self.accepts_by_structure(wide_item, narrow_item, compared)
            }
            (
                Some(Type::Class { name, args }),
                Some(Type::Class {
                    name: narrow_name,
                    args: narrow_args,
                }),
            ) if name != narrow_name => {
                let (Some(slots), Some(held)) = (
                    self.declared_property_types(name, args),
                    self.declared_property_types(narrow_name, narrow_args),
                ) else {
                    return false;
                };
                slots.len() == held.len()
                    && slots.into_iter().all(|(property, slot)| {
                        held.iter().any(|(own, ty)| {
                            *own == property && self.accepts_by_structure(slot, *ty, compared)
                        })
                    })
            }
            _ => false,
        }
    }

    /// The parameters of `overload` a type parameter types that `arguments`
    /// gives a value, never `undefined`. A default such a parameter has is of
    /// one type (`value: T = 0 as T`), and a call that gives the parameter does
    /// not run it.
    fn params_given(&mut self, overload: &OverloadSignature, arguments: &[TsTypeId]) -> Vec<usize> {
        (0..overload.params.len().min(arguments.len()))
            .filter(|index| {
                let declared = overload.params.get(*index).copied();
                let argument = arguments.get(*index).copied();
                declared.is_some_and(|ty| self.mentions_type_params(ty, &overload.type_params))
                    && argument
                        .and_then(|argument| self.checker_type_spelled(argument))
                        .is_some_and(|ty| self.is_never_undefined(ty))
            })
            .collect()
    }

    /// Whether no value of type `ty` is `undefined`.
    fn is_never_undefined(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.is_never_undefined(*arm)),
            Some(Type::Optional(..) | Type::None(_) | Type::Unknown | Type::TypeParam { .. })
            | None => false,
            Some(_) => true,
        }
    }

    /// Bind each of `type_params` no argument binds to what the checker inferred
    /// it as: the `T = number` of a call that leaves out the parameter of type
    /// `T`.
    fn bind_as_inferred(
        &mut self,
        type_params: &[smelt_hir::TypeParamDef],
        instance: Option<&Instantiation>,
        bindings: &mut HashMap<smelt_hir::Symbol, TypeId>,
    ) {
        for param in type_params {
            if bindings.contains_key(&param.name) {
                continue;
            }
            let inferred = self.ctx.krate.symbols.get(param.name).and_then(|source| {
                let arguments = &instance?.arguments;
                let (_, inferred) = arguments.iter().find(|(name, _)| name.as_str() == source)?;
                Some(*inferred)
            });
            if let Some(ty) = inferred.and_then(|inferred| self.checker_type_spelled(inferred)) {
                bindings.insert(param.name, ty);
            }
        }
    }

    /// Bind each type parameter that stands for the arguments of a function, and
    /// whose elements the program counts, to the list the checker's tuple is
    /// (`TsTypeFacts::tuple_is_shared`): the parameters of `(a: number, b?:
    /// string) => void` do not say how many arguments came.
    fn bind_counted_lists(
        &mut self,
        type_params: &[smelt_hir::TypeParamDef],
        instance: Option<&Instantiation>,
        bindings: &mut HashMap<smelt_hir::Symbol, TypeId>,
    ) {
        let Some(instance) = instance else {
            return;
        };
        for param in type_params {
            // One that stands for the elements of its list has no list to bind.
            if self.ctx.element_carried_type_params.contains(&param.name) {
                continue;
            }
            let inferred = self.ctx.krate.symbols.get(param.name).and_then(|source| {
                let named = |(name, _): &&(String, TsTypeId)| name.as_str() == source;
                instance.arguments.iter().find(named)
            });
            let Some(list) = inferred.and_then(|(_, ty)| self.checker_type_spelled(*ty)) else {
                continue;
            };
            if !self.ctx.krate.types.tuple_list_positions(list).is_empty() {
                bindings.insert(param.name, list);
            }
        }
    }

    /// Bind each type parameter that extends one bound to a dictionary to that
    /// dictionary, where it was inferred as a record of the dictionary's
    /// values, and answer the records replaced.
    ///
    /// `isEqual<T, S extends T>(data: T, other: S)` takes `table: Record<string,
    /// number>` and `{ a: 1 }`: the literal is a `T`, and the body reads both
    /// the one way it reads a `T`.
    fn read_at_dictionary_bounds(
        &mut self,
        type_params: &[smelt_hir::TypeParamDef],
        instance: Option<&Instantiation>,
        bindings: &mut HashMap<smelt_hir::Symbol, TypeId>,
    ) -> HashMap<TypeId, TypeId> {
        let mut narrowed = HashMap::new();
        for param in type_params {
            let Some(Type::TypeParam { name: bound }) = param
                .constraint
                .and_then(|constraint| self.ctx.krate.types.get(constraint))
            else {
                continue;
            };
            let Some(&dictionary) = bindings.get(bound) else {
                continue;
            };
            // A parameter only a conditional type names (`T extends U ? S :
            // never`) is bound by no slot.
            let record = bindings.get(&param.name).copied().or_else(|| {
                let source = self.ctx.krate.symbols.get(param.name)?;
                let (_, inferred) = instance?
                    .arguments
                    .iter()
                    .find(|(name, _)| name.as_str() == source)?;
                self.checker_type_spelled(*inferred)
            });
            let Some(record) = record else {
                continue;
            };
            if self.uniform_dictionary(record) == Some(dictionary) {
                bindings.insert(param.name, dictionary);
                narrowed.insert(record, dictionary);
            }
        }
        narrowed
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
        argument_type(self.ts_facts?, &call.signature, index)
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

    /// Whether a value of the checker type `id` can be `undefined`.
    fn checker_type_admits_undefined(&self, id: TsTypeId) -> bool {
        match self
            .ts_facts
            .and_then(|facts| facts.types.get(id))
            .map(|ty| &ty.kind)
        {
            Some(
                TsTypeKind::Undefined | TsTypeKind::Void | TsTypeKind::Unknown | TsTypeKind::Any,
            ) => true,
            Some(TsTypeKind::Union { members, .. }) => members
                .iter()
                .any(|member| self.checker_type_admits_undefined(*member)),
            _ => false,
        }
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

    /// The dictionary a record `ty` of one value type is, optional where `ty`
    /// is ([`Self::uniform_dictionary`]).
    fn uniform_dictionary_slot(&mut self, ty: TypeId) -> Option<TypeId> {
        if let Some(&Type::Optional(inner, absence)) = self.ctx.krate.types.get(ty) {
            let dictionary = self.uniform_dictionary(inner)?;
            return Some(
                self.ctx
                    .krate
                    .types
                    .intern(Type::Optional(dictionary, absence)),
            );
        }
        self.uniform_dictionary(ty)
    }

    /// The checker type `resolved`, in HIR, for a slot declared `declared`.
    fn checker_slot_type(&mut self, declared: TypeId, resolved: TsTypeId) -> Option<TypeId> {
        let ty = self.checker_type_spelled(resolved)?;
        if self.type_mentions_unknown(ty) || self.type_mentions_never(ty) {
            return None;
        }
        // The checker spells `Record<K, V>` at `K = "a" | "b"` with its keys,
        // `{ a: V; b: V }`. The body reads a dictionary, by keys it computes.
        let slot = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, declared).0;
        if matches!(self.ctx.krate.types.get(slot), Some(Type::Dict(..)))
            && let Some(dictionary) = self.uniform_dictionary_slot(ty)
        {
            return Some(dictionary);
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
            Type::Function(function) if let Type::Function(given) = &actual_ty => {
                let own = function.parameters();
                for (part, instance) in self.signature_parts(own, function.return_ty, given) {
                    self.collect_instance_bindings(part, instance, bindings);
                }
            }
            _ if self.same_shape(declared, actual) => {
                for (part, instance) in declared_ty.children().zip(actual_ty.children()) {
                    self.collect_instance_bindings(part, instance, bindings);
                }
            }
            _ => {}
        }
    }

    /// The parts of a signature that takes `own` and answers `result`, each with
    /// what stands for it in `given`: a parameter with the type `given` passes at
    /// its position, whichever of the two collects its arguments there, and the
    /// result. In `(value: T) => T` read as an `(...args: number[]) => number`,
    /// `T` is `number` and not the list. A parameter of type `never` takes no
    /// argument, so it says nothing of the other's.
    ///
    /// An argument list (`...args: A`) stands for the parameters from its
    /// position on, as the tuple of them: `A` is `[x: number]` for
    /// `(x: number) => number`.
    pub(in crate::lowering) fn signature_parts(
        &mut self,
        own: ParameterList<'_>,
        result: TypeId,
        given: &FunctionType,
    ) -> Vec<(TypeId, TypeId)> {
        let types = &mut self.ctx.krate.types;
        let taken = given.parameters();
        let mut parts: Vec<(TypeId, TypeId)> = if own.rest == taken.rest {
            own.types
                .iter()
                .copied()
                .zip(taken.types.iter().copied())
                .collect()
        } else {
            (0..own.types.len().max(taken.types.len()))
                .filter_map(|index| own.argument(index, types).zip(taken.argument(index, types)))
                .collect()
        };
        parts.retain(|(_, passed)| !matches!(types.get(*passed), Some(Type::Never)));
        if let Some(index) = own.rest
            && let Some(&list) = own.types.get(index)
            && matches!(types.get(list), Some(Type::TypeParam { .. }))
            && taken.rest.is_none()
            && let Some(listed) = taken.types.get(index..)
        {
            parts.push((list, types.intern(Type::Tuple(listed.to_vec()))));
        }
        parts.push((result, given.return_ty));
        parts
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
                | Type::Variants(_)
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
