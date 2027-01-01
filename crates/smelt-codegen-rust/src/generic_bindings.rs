//! Conservative call-site binding of free-function type parameters.
//!
//! This module is deliberately independent of Rust source rendering. Both the
//! crate-wide generic-safety analysis and the emitter can therefore consume the
//! same directional MIR matcher without growing subtly different inference
//! rules.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the binding analysis is shared with sibling codegen modules"
)]

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use smelt_hir::{FunctionType, Rewrite, Symbol, Table, Type, TypeId, TypeInterner, rewritten};
use smelt_mir::{Constant, Mir, MirFunction, Operand, Place};

/// Why a declared type shape cannot safely collect call-site evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BindingUnsupportedReason {
    /// The declared or actual type is a union, whose Rust representation erases.
    Union,
    /// Declared and actual type constructors do not correspond.
    ShapeMismatch,
    /// Function arity or rest-parameter layout does not correspond.
    ///
    /// Also reported for a whole call site whose callee packs a rest parameter:
    /// the emitter packs the trailing arguments into one list before the call,
    /// a transformation positional argument alignment cannot represent.
    FunctionShape,
    /// The operand is a field or index projection whose type is not stored on it.
    ProjectedOperand,
    /// A literal's primitive type is unexpectedly absent from the MIR interner.
    MissingLiteralType,
}

/// Evidence collected for one callee type parameter at one call site.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TypeParamBinding {
    /// No argument supplied evidence for the parameter.
    Unbound,
    /// The parameter is pinned to a concrete MIR type.
    Concrete(TypeId),
    /// Its only observed evidence is emitted through an erased representation.
    Erased,
    /// Independent arguments require incompatible concrete instantiations.
    Conflict {
        /// First concrete type observed.
        first: TypeId,
        /// Incompatible concrete type observed later.
        second: TypeId,
    },
    /// The matcher intentionally declines to infer from this shape.
    Unsupported(BindingUnsupportedReason),
}

impl TypeParamBinding {
    /// Combine another observation without allowing weak evidence to discard a
    /// concrete binding obtained from a direct argument.
    fn merge(self, observation: Self) -> Self {
        match (self, observation) {
            (Self::Conflict { first, second }, _) | (_, Self::Conflict { first, second }) => {
                Self::Conflict { first, second }
            }
            (Self::Concrete(first), Self::Concrete(second)) if first != second => {
                Self::Conflict { first, second }
            }
            (Self::Concrete(ty), _) | (_, Self::Concrete(ty)) => Self::Concrete(ty),
            (Self::Erased, _) | (_, Self::Erased) => Self::Erased,
            (Self::Unsupported(reason), _) | (_, Self::Unsupported(reason)) => {
                Self::Unsupported(reason)
            }
            (Self::Unbound, Self::Unbound) => Self::Unbound,
        }
    }
}

/// Ordered bindings for all type parameters declared by one callee.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CalleeTypeParamBindings {
    /// Bindings in source declaration order for deterministic diagnostics.
    bindings: IndexMap<Symbol, TypeParamBinding>,
}

impl CalleeTypeParamBindings {
    /// A binding map declaring `names`, every entry left `Unbound` for the
    /// caller to state.
    pub(crate) fn unbound(names: impl IntoIterator<Item = Symbol>) -> Self {
        Self {
            bindings: names
                .into_iter()
                .map(|name| (name, TypeParamBinding::Unbound))
                .collect(),
        }
    }

    /// A binding map declaring the parameters of `stated`, each bound to its type.
    pub(crate) fn stated(stated: impl IntoIterator<Item = (Symbol, TypeId)>) -> Self {
        Self {
            bindings: stated
                .into_iter()
                .map(|(name, ty)| (name, TypeParamBinding::Concrete(ty)))
                .collect(),
        }
    }

    /// Overwrite one declared parameter's binding outright.
    ///
    /// Test-only, and deliberately not a `merge`: a test wants the state it
    /// names, not the state merging would negotiate.
    #[cfg(test)]
    pub(crate) fn set_for_test(&mut self, name: Symbol, binding: TypeParamBinding) {
        self.bindings.insert(name, binding);
    }

    /// Bind a declared parameter to `ty`, which the call states, whatever its
    /// arguments say.
    pub(crate) fn state(&mut self, name: Symbol, ty: TypeId) {
        if let Some(binding) = self.bindings.get_mut(&name) {
            *binding = TypeParamBinding::Concrete(ty);
        }
    }

    /// Bind each parameter whose evidence conflicts to the type `stronger`
    /// evidence gives it.
    pub(crate) fn settle_conflicts_with(&mut self, stronger: &Self) {
        for (name, binding) in &mut self.bindings {
            if let (TypeParamBinding::Conflict { .. }, Some(TypeParamBinding::Concrete(ty))) =
                (*binding, stronger.get(*name))
            {
                *binding = TypeParamBinding::Concrete(ty);
            }
        }
    }

    /// Merge `other`'s evidence for each parameter this map declares, as one
    /// more observation of it (a conflicting binding stays a conflict).
    pub(crate) fn observe_all(&mut self, other: &Self) {
        for (name, binding) in &other.bindings {
            self.observe(*name, *binding);
        }
    }

    /// Declare each of `names` the map does not hold yet as `Erased`.
    ///
    /// A call that monomorphizes a callee binds only the parameters the callee
    /// lifts; one it does not lift is rendered as the erased carrier in the
    /// emitted signature, and a type that mentions it at the call site (a
    /// generic union over a lifted and an erased parameter) renders it so too,
    /// rather than reading as a parameter the matcher never saw.
    pub(crate) fn declare_erased(&mut self, names: impl IntoIterator<Item = Symbol>) {
        for name in names {
            self.bindings
                .entry(name)
                .or_insert(TypeParamBinding::Erased);
        }
    }

    /// A binding map declaring each of `names` `Erased`: the bindings of a
    /// call into a callee whose emitted signature renders every one of its
    /// type parameters as the erased carrier (it emits no generics, or this
    /// call site demotes), so a type the call mentions them in reads each one
    /// as `SmeltUnknown`, not as a parameter of the caller's scope.
    pub(crate) fn all_erased(names: impl IntoIterator<Item = Symbol>) -> Self {
        Self {
            bindings: names
                .into_iter()
                .map(|name| (name, TypeParamBinding::Erased))
                .collect(),
        }
    }

    /// These bindings with every parameter that is not `Concrete` pinned to
    /// `carrier` (the erased carrier's type), so a substitution spells the
    /// type the call really evaluates to: an erased parameter renders as
    /// `SmeltUnknown`, so the callee's `T[]` arm is a `SmeltUnknown[]` here.
    pub(crate) fn erased_pinned_to(&self, carrier: TypeId) -> Self {
        Self {
            bindings: self
                .bindings
                .iter()
                .map(|(name, binding)| {
                    let pinned = match binding {
                        TypeParamBinding::Concrete(ty) => TypeParamBinding::Concrete(*ty),
                        TypeParamBinding::Unbound
                        | TypeParamBinding::Erased
                        | TypeParamBinding::Conflict { .. }
                        | TypeParamBinding::Unsupported(_) => TypeParamBinding::Concrete(carrier),
                    };
                    (*name, pinned)
                })
                .collect(),
        }
    }

    /// Return the collected binding for `name`.
    pub(crate) fn get(&self, name: Symbol) -> Option<TypeParamBinding> {
        self.bindings.get(&name).copied()
    }

    /// Return whether every declared parameter has one unambiguous concrete binding.
    pub(crate) fn all_concrete(&self) -> bool {
        self.bindings
            .iter()
            .all(|(_, binding)| matches!(binding, TypeParamBinding::Concrete(_)))
    }

    /// The type of each parameter that has one.
    pub(crate) fn concrete(&self) -> impl Iterator<Item = TypeId> + '_ {
        self.bindings.values().filter_map(|binding| {
            if let TypeParamBinding::Concrete(ty) = binding {
                Some(*ty)
            } else {
                None
            }
        })
    }

    /// Record evidence for one declared parameter.
    fn observe(&mut self, name: Symbol, observation: TypeParamBinding) {
        if let Some(binding) = self.bindings.get_mut(&name) {
            *binding = binding.merge(observation);
        }
    }

    /// Mark every declared type parameter occurring within `ty` with weak evidence.
    fn observe_occurrences(&mut self, mir: &Mir, ty: TypeId, observation: TypeParamBinding) {
        let mut names = HashSet::new();
        collect_type_param_occurrences(mir, ty, &mut names);
        for name in names {
            self.observe(name, observation);
        }
    }
}

/// Collect call-site bindings by matching actual argument types against the
/// callee's declared parameter patterns.
///
/// Resolves each argument's static type with the emitter-free
/// [`operand_type`], which fails closed on field and index projections. The
/// emitter has a richer resolver and passes its answers to
/// [`collect_bindings_from_types`] directly; see that function's docstring for
/// why the two are allowed to differ, and in which direction.
pub(crate) fn collect_bindings(
    mir: &Mir,
    target_function: &MirFunction,
    source_function: &MirFunction,
    args: &[Operand],
) -> CalleeTypeParamBindings {
    collect_bindings_in_scope(
        mir,
        target_function,
        source_function,
        args,
        &HashSet::new(),
        &|ty| crate::union_storage::union_is_concrete(mir, ty, &|_| false),
    )
}

/// Like `collect_bindings`, retaining caller parameters that can carry a forwarded bound.
pub(crate) fn collect_bindings_in_scope(
    mir: &Mir,
    target_function: &MirFunction,
    source_function: &MirFunction,
    args: &[Operand],
    caller_generics: &HashSet<Symbol>,
    unions: &dyn UnionStorage,
) -> CalleeTypeParamBindings {
    let type_params = target_function
        .type_params
        .iter()
        .map(|param| param.name)
        .collect::<Vec<_>>();

    // Positional alignment cannot represent a packed rest parameter: the
    // emitter collects the trailing arguments into one list before the call, so
    // `params[i]` and `args[i]` stop corresponding at the rest position. Fail
    // closed for the whole call site rather than matching a list pattern against
    // a single element type.
    if target_function.rest.is_some() {
        let mut bindings = unbound_bindings(&type_params);
        for (_, binding) in &mut bindings.bindings {
            *binding = binding.merge(TypeParamBinding::Unsupported(
                BindingUnsupportedReason::FunctionShape,
            ));
        }
        return bindings;
    }

    let mut declared = Vec::new();
    let mut actual = Vec::new();
    // Declared positions whose argument type could not be resolved at all. They
    // carry no positional evidence, so they are recorded as weak evidence on
    // every type parameter they mention after the positional pass.
    let mut unresolved = Vec::new();
    for (index, param) in target_function.params.iter().enumerate() {
        let Some(declared_ty) = target_function
            .locals
            .get(usize::try_from(param.0).unwrap_or(usize::MAX))
            .map(|local| local.ty)
        else {
            continue;
        };
        let actual_ty = match args.get(index) {
            None => None,
            Some(argument) => match operand_type(mir, source_function, argument) {
                Ok(resolved) => Some(resolved),
                Err(reason) => {
                    unresolved.push((declared_ty, reason));
                    None
                }
            },
        };
        declared.push(declared_ty);
        actual.push(actual_ty);
    }

    let mut bindings = collect_bindings_from_types_in_scope(
        mir,
        &type_params,
        &declared,
        &actual,
        caller_generics,
        unions,
    );
    for (declared_ty, reason) in unresolved {
        bindings.observe_occurrences(mir, declared_ty, TypeParamBinding::Unsupported(reason));
    }
    bindings
}

/// Collect call-site bindings from already-resolved declared and actual types.
///
/// This is the positional core of [`collect_bindings`], exposed so the emitter
/// can supply the two things it knows better than the emitter-free path can:
///
/// * the *emitted* parameter types, which are what the generated Rust call has
///   to satisfy. They can differ from the callee's MIR locals (a cross-module
///   overload, an erased signature), and binding against one while rendering
///   against the other would let the two disagree;
/// * argument types resolved through the emitter's own place typing, which
///   handles `Place::Field` and `Place::Index` projections that
///   [`operand_type`] deliberately refuses.
///
/// The two resolvers are allowed to differ only in that direction. The
/// crate-wide generic-safety scan in [`crate::classes`] keeps the stricter one
/// because it decides whether a callee is emitted generically *at all*: failing
/// closed there demotes one function, which is always sound. Failing closed at a
/// single call site would instead force an erased argument into a call the
/// definition already emits generically, so the emitter needs the resolver that
/// answers for more shapes.
///
/// `actual[i] == None` means "no evidence at this position" (an omitted
/// argument, or one whose type the caller declined to resolve) and leaves the
/// mentioned parameters `Unbound`.
pub(crate) fn collect_bindings_from_types(
    mir: &Mir,
    type_params: &[Symbol],
    declared: &[TypeId],
    actual: &[Option<TypeId>],
) -> CalleeTypeParamBindings {
    collect_bindings_from_types_in_scope(
        mir,
        type_params,
        declared,
        actual,
        &HashSet::new(),
        &|ty| crate::union_storage::union_is_concrete(mir, ty, &|_| false),
    )
}

/// [`collect_bindings_from_types`] at a call site inside a function whose own
/// real Rust generics are `caller_generics`.
///
/// An argument typed by one of those parameters is a genuine instantiation:
/// `inner(xs)` inside `outer<T>` binds `inner`'s parameter to `outer`'s `T`,
/// which rustc infers exactly. Every other type parameter is from a scope that
/// erased it here and stays `Erased`. Before type parameters carried their
/// declaration's identity this case was answered by accident: the two `T`s
/// were one symbol, so the callee's parameter rendered as the caller's.
pub(crate) fn collect_bindings_from_types_in_scope(
    mir: &Mir,
    type_params: &[Symbol],
    declared: &[TypeId],
    actual: &[Option<TypeId>],
    caller_generics: &HashSet<Symbol>,
    unions: &dyn UnionStorage,
) -> CalleeTypeParamBindings {
    let mut bindings = unbound_bindings(type_params);
    let own_params = type_params.iter().copied().collect::<HashSet<_>>();
    let scope = MatchScope {
        own_params: &own_params,
        caller_generics,
        unions,
    };
    for (index, declared_ty) in declared.iter().enumerate() {
        let Some(Some(actual_ty)) = actual.get(index).copied() else {
            continue;
        };
        match_types_in(mir, *declared_ty, actual_ty, &scope, &mut bindings);
    }
    bindings
}

/// Whether `ty` mentions at least one type parameter and every type parameter
/// it mentions is in `scope`.
pub(crate) fn type_mentions_only_params(mir: &Mir, ty: TypeId, scope: &HashSet<Symbol>) -> bool {
    let mut names = HashSet::new();
    collect_type_param_occurrences(mir, ty, &mut names);
    !names.is_empty() && names.iter().all(|name| scope.contains(name))
}

/// Bind a generic class's type parameters from a concrete receiver type.
///
/// A method of `class Box<T>` is emitted inside `impl<T> Box<T>`, so a call on a
/// `Box<f64>` receiver instantiates `T = f64`. The receiver type is the whole
/// evidence: no argument matching is involved, and no interning is required,
/// because every class argument is already a `TypeId` in the receiver's type.
///
/// A receiver that is not a `Class` with the expected argument count (an erased
/// receiver, a union, a structurally different class) pins nothing:
/// every parameter is reported `Unsupported`, which
/// [`CalleeTypeParamBindings::all_concrete`] rejects.
pub(crate) fn bind_class_type_params(
    mir: &Mir,
    class_type_params: &[Symbol],
    receiver_ty: TypeId,
    unions: &dyn UnionStorage,
) -> CalleeTypeParamBindings {
    bind_class_type_params_in_scope(mir, class_type_params, receiver_ty, &HashSet::new(), unions)
}

/// [`bind_class_type_params`] at a call site inside a function whose own real
/// Rust generics are `caller_generics`: a receiver `Box<T>` at one of those
/// parameters instantiates the class at it, as an argument does
/// ([`collect_bindings_from_types_in_scope`]).
pub(crate) fn bind_class_type_params_in_scope(
    mir: &Mir,
    class_type_params: &[Symbol],
    receiver_ty: TypeId,
    caller_generics: &HashSet<Symbol>,
    unions: &dyn UnionStorage,
) -> CalleeTypeParamBindings {
    let mut bindings = unbound_bindings(class_type_params);
    let Some(Type::Class { args, .. }) = mir.types.get(receiver_ty) else {
        return unsupported_bindings(class_type_params, BindingUnsupportedReason::ShapeMismatch);
    };
    if args.len() != class_type_params.len() {
        return unsupported_bindings(class_type_params, BindingUnsupportedReason::ShapeMismatch);
    }
    for (name, arg) in class_type_params.iter().zip(args) {
        let caller_generic = matches!(mir.types.get(*arg),
            Some(Type::TypeParam { name }) if caller_generics.contains(name));
        let observation = if actual_type_is_erased(mir, *arg, unions) && !caller_generic {
            TypeParamBinding::Erased
        } else {
            TypeParamBinding::Concrete(*arg)
        };
        bindings.observe(*name, observation);
    }
    bindings
}

/// Bind a generated record's own type parameters to the arguments its Rust
/// type is instantiated at, as the record's struct fields see them.
///
/// Unlike [`bind_class_type_params`], which answers whether a CALL can be
/// monomorphized and so declines (`Erased`) for an erased union or a
/// type-parameter argument, this states what Rust instantiated: `Match<SmeltUnion1339>`
/// instantiates `&i` as `&SmeltUnion1339`, whatever a call would decide. Each
/// argument renders by its own rule (a union as its generated enum or the
/// carrier, a type parameter spelled where the scope declares it). `never`
/// stays erased: it has no value, and rendering it records an erasure.
pub(crate) fn bind_record_instantiation(
    mir: &Mir,
    record_type_params: &[Symbol],
    record_ty: TypeId,
) -> CalleeTypeParamBindings {
    let Some(Type::Class { args, .. }) = mir.types.get(record_ty) else {
        return unsupported_bindings(record_type_params, BindingUnsupportedReason::ShapeMismatch);
    };
    if args.len() != record_type_params.len() {
        return unsupported_bindings(record_type_params, BindingUnsupportedReason::ShapeMismatch);
    }
    bind_to_arguments(mir, record_type_params, args)
}

/// Bind each of `type_params` to the type argument in `args` at its position. An
/// argument that is itself a type parameter is one of the scope the record is
/// named in.
pub(crate) fn bind_to_arguments(
    mir: &Mir,
    type_params: &[Symbol],
    args: &[TypeId],
) -> CalleeTypeParamBindings {
    let mut bindings = unbound_bindings(type_params);
    for (name, arg) in type_params.iter().zip(args) {
        let observation = if matches!(mir.types.get(*arg), Some(Type::Never) | None) {
            TypeParamBinding::Erased
        } else {
            TypeParamBinding::Concrete(*arg)
        };
        bindings.observe(*name, observation);
    }
    bindings
}

/// Build a binding map declaring `type_params`, every entry `Unbound`.
fn unbound_bindings(type_params: &[Symbol]) -> CalleeTypeParamBindings {
    CalleeTypeParamBindings {
        bindings: type_params
            .iter()
            .map(|name| (*name, TypeParamBinding::Unbound))
            .collect(),
    }
}

/// Build a binding map declaring `type_params`, every entry `Unsupported`.
fn unsupported_bindings(
    type_params: &[Symbol],
    reason: BindingUnsupportedReason,
) -> CalleeTypeParamBindings {
    CalleeTypeParamBindings {
        bindings: type_params
            .iter()
            .map(|name| (*name, TypeParamBinding::Unsupported(reason)))
            .collect(),
    }
}

/// Apply `bindings` to a declared callee type and return the interned MIR type
/// the substitution produces.
///
/// This is the recursive return substitution the composite-generic-return work
/// is built on: `List<T>` with `{T -> Float}` resolves to the interned
/// `List<Float>`, which is the type the emitted Rust call really produces at a
/// monomorphized call site.
///
/// The MIR type table is frozen by the time codegen runs, so a substituted type
/// can only be *found*, never minted. That is not a limitation in practice: the
/// substituted type is by construction a type the caller already mentions (it is
/// the type of the value flowing out of the call), and every sub-component of an
/// interned composite is itself interned. When the lookup nevertheless fails,
/// `None` is the honest answer and the call site demotes to erasure.
///
/// Fails closed — `None` — on:
///
/// * a type parameter whose binding is anything but `Concrete`, and on one the
///   callee does not declare at all (an unrelated scope's `T`, which has no
///   instantiation here);
/// * a `Union` anywhere in the pattern: unions erase to `SmeltUnknown` in
///   emitted Rust, so a substituted union is not a type the generated call can
///   be claimed to produce;
/// * a substituted type that is absent from the frozen interner.
///
/// A declared type mentioning no type parameter at all substitutes to itself,
/// which is the honest answer.
pub(crate) fn substituted_type_id(
    mir: &Mir,
    declared: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> Option<TypeId> {
    let resolve = |name| match bindings.get(name) {
        Some(TypeParamBinding::Concrete(bound)) => Some(bound),
        _ => None,
    };
    substitute_type(mir, declared, &resolve, Unrewritable::FailClosed)
}

/// [`substituted_type_id`], interning a rewritten layer the frozen interner
/// does not hold yet (`intern_late`) instead of failing.
///
/// For a site that must NAME the instantiated type to extract an erased value
/// at it: an erased method value handed to a generic class's callback slot is
/// recovered at the slot's type with the class's parameters bound, a type no
/// earlier phase had reason to intern. A parameter left unbound, or a union
/// whose members the bindings would change, still answers `None`.
pub(crate) fn substituted_type_id_interning(
    mir: &Mir,
    declared: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> Option<TypeId> {
    // A union whose members moved names a generated enum no phase planned.
    substituted_with_unions(mir, declared, bindings, &|_| None)
}

/// [`substituted_type_id_interning`] for the Rust type of a value: a union whose members
/// moved is `unknown`, which is how it is stored, unless `is_stored` says it has an enum.
pub(crate) fn substituted_storage_type(
    mir: &Mir,
    declared: TypeId,
    bindings: &CalleeTypeParamBindings,
    is_stored: &dyn Fn(TypeId) -> bool,
) -> Option<TypeId> {
    substituted_with_unions(mir, declared, bindings, &|union| {
        (!is_stored(union)).then(|| mir.types.intern_late(Type::Unknown))
    })
}

/// `declared` at `bindings`, where `moved_union` answers for a union whose members they
/// change.
fn substituted_with_unions(
    mir: &Mir,
    declared: TypeId,
    bindings: &CalleeTypeParamBindings,
    moved_union: &dyn Fn(TypeId) -> Option<TypeId>,
) -> Option<TypeId> {
    let mut table = OutsideUnions {
        table: Unpacked(&mir.types),
        moved_union,
    };
    rewritten(&mut table, declared, |_, _, kind| {
        match kind.param().map(|name| bindings.get(name)) {
            Some(Some(TypeParamBinding::Concrete(bound))) => Rewrite::To(bound),
            Some(Some(_)) => Rewrite::Fail,
            // A parameter this call does not bind is not the callee's.
            Some(None) | None => Rewrite::Parts,
        }
    })
}

/// The table, a parameter list packed in one of tuple type written out
/// ([`flatten_packed_rest`]).
pub(crate) struct Unpacked<'a>(pub(crate) &'a TypeInterner);

impl Table for Unpacked<'_> {
    fn types(&self) -> &TypeInterner {
        self.0
    }

    fn put(&mut self, ty: Type) -> Option<TypeId> {
        Some(self.0.intern_late(flatten_packed_rest(self.0, ty)))
    }
}

/// [`Unpacked`], where `moved_union` answers for a union of substituted arms: no enum is
/// generated for one the program does not name.
struct OutsideUnions<'a> {
    /// The types being rewritten.
    table: Unpacked<'a>,
    /// The type that stands for a union of substituted arms.
    moved_union: &'a dyn Fn(TypeId) -> Option<TypeId>,
}

impl Table for OutsideUnions<'_> {
    fn types(&self) -> &TypeInterner {
        self.table.types()
    }

    fn put(&mut self, ty: Type) -> Option<TypeId> {
        self.table.put(ty)
    }

    fn put_for(&mut self, of: TypeId, ty: Type) -> Option<TypeId> {
        if matches!(ty, Type::Union(_)) {
            (self.moved_union)(of)
        } else {
            self.put(ty)
        }
    }
}

/// Whether a value of type `kind` converts to another instance of the same
/// container by converting what it holds.
pub(crate) const fn converts_element_by_element(kind: &Type) -> bool {
    matches!(
        kind,
        Type::List(_)
            | Type::Set(_)
            | Type::Dict(..)
            | Type::JsMap(..)
            | Type::Tuple(_)
            | Type::Optional(..)
            | Type::Future(_)
    )
}

/// Whether a value of type `source`, in a body written in `language`, is
/// converted to `target` by wrapping it: the converted value is the same
/// object, so nothing written to one is missing from the other.
///
/// A value enters a union that has its type as an arm, and an optional of a
/// type it enters, and an instance a slot of a class above its own. A list, a map or a record of another element type is not
/// wrapped but rebuilt, so it does not.
pub(crate) fn injects(
    mir: &Mir,
    language: smelt_hir::Language,
    source: TypeId,
    target: TypeId,
) -> bool {
    if source == target {
        return true;
    }
    let (Some(from), Some(to)) = (mir.types.get(source), mir.types.get(target)) else {
        return false;
    };
    let enters = |arm: TypeId| injects(mir, language, source, arm);
    match (from, to) {
        (Type::None(absent), Type::Optional(present, absence)) => {
            absent == absence || enters(*present)
        }
        (Type::Optional(held, absent), Type::Optional(present, absence)) => {
            // The layers of a type argument that is absent itself may be the other
            // way around: each absent value then goes to its own.
            let admits = |ty| {
                let (_, undefined, null) = smelt_hir::type_normalize::peel_optional(&mir.types, ty);
                match absent {
                    smelt_hir::Absence::Undefined => undefined,
                    smelt_hir::Absence::Null => null,
                    // `NotImplemented` is an answer, which `peel_optional` leaves in place.
                    smelt_hir::Absence::Declined => false,
                }
            };
            absent == absence && injects(mir, language, *held, *present)
                || enters(*present)
                || admits(target) && injects(mir, language, *held, target)
        }
        (_, Type::Optional(present, _)) => enters(*present),
        (Type::Union(arms), Type::Union(_)) => {
            arms.iter().all(|arm| injects(mir, language, *arm, target))
        }
        (_, Type::Union(arms)) => arms.iter().any(|arm| enters(*arm)),
        // One JavaScript `number`, in two Rust types. A Python `int` and
        // `float` are two types, and print differently.
        (Type::Int | Type::FixedInt(_), Type::Float) => language == smelt_hir::Language::TypeScript,
        (Type::Class { name, .. }, Type::Class { name: ancestor, .. }) => {
            name != ancestor && crate::classes::is_self_or_ancestor(mir, *ancestor, *name)
        }
        _ => false,
    }
}

/// Whether `declared` at `bindings` is a type whose absent values sit in other
/// layers than in the Rust type the callee is instantiated at.
///
/// A callee's `T | null` is an `Option<T>` whose `None` is `null`. At `T =
/// number | undefined` that is an `Option<Option<f64>>` with `null` outside,
/// and the type `number | null | undefined` has `undefined` outside
/// (`docs/null-and-undefined.md`): a value of one read as the other swaps the
/// two.
pub(crate) fn moves_absence(
    mir: &Mir,
    declared: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> bool {
    use smelt_hir::Absence;
    mir.types.holds(declared, |kind| {
        if let Type::Optional(inner, Absence::Null) = kind
            && let Some(Type::TypeParam { name }) = mir.types.get(*inner)
            && let Some(TypeParamBinding::Concrete(bound)) = bindings.get(*name)
        {
            matches!(
                mir.types.get(bound),
                Some(Type::Optional(_, Absence::Undefined))
            )
        } else {
            false
        }
    })
}

/// The type a call at `bindings` returns, for a callee declared to return
/// `declared`, when that return holds the callee's own generic unions.
///
/// `list[T | int]` at `T = float` is a list of the callee's enum at the bound
/// argument (`SmeltUnionN<f64>`). No MIR type names that enum, so each union
/// `is_generic_union` accepts stays as declared, for the result to convert arm
/// by arm where it sits (`call_result_at`); everything around it is bound.
///
/// `None` when no such union is inside, and when one sits where a value cannot
/// be converted in place (a function's signature, a class argument).
pub(crate) fn substituted_around_unions(
    mir: &Mir,
    declared: TypeId,
    bindings: &CalleeTypeParamBindings,
    is_generic_union: &dyn Fn(TypeId) -> bool,
) -> Option<TypeId> {
    if is_generic_union(declared) {
        return Some(declared);
    }
    if let Some(bound) = substituted_type_id_interning(mir, declared, bindings) {
        return Some(bound);
    }
    let kind = mir.types.get(declared)?;
    if !converts_element_by_element(kind) {
        return None;
    }
    let rewritten = kind.try_map_children(|child| {
        substituted_around_unions(mir, child, bindings, is_generic_union)
    })?;
    if rewritten == *kind {
        return Some(declared);
    }
    Some(
        mir.types
            .lookup_like(declared, &rewritten)
            .unwrap_or_else(|| mir.types.intern_late(rewritten)),
    )
}

/// Substitutes `substitutions` through `ty`, keeping the declared type of any
/// layer whose rewrite is not interned.
///
/// Codegen holds `&Mir` and cannot intern, so for a caller that wants a best
/// answer rather than a proof this is the honest fallback.
pub(crate) fn substitute_existing_type(
    mir: &Mir,
    ty: TypeId,
    substitutions: &HashMap<Symbol, TypeId>,
) -> TypeId {
    if substitutions.is_empty() {
        return ty;
    }
    let resolve = |name| substitutions.get(&name).copied();
    substitute_type(mir, ty, &resolve, Unrewritable::KeepDeclared).unwrap_or(ty)
}

/// What a substitution does with a layer it cannot rewrite: a parameter it has
/// no type for, a rewritten type the frozen interner does not hold, and (when
/// failing closed) a union, which erases.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unrewritable {
    /// The whole substitution answers `None`.
    FailClosed,
    /// That layer stays as declared.
    KeepDeclared,
}

/// The one substitution: replaces each type parameter `resolve` has a type for,
/// reusing `declared` when nothing moved.
///
/// The interner is frozen during codegen, so a rewritten layer is a lookup,
/// never an insert.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the catch-all rewrites through `Type::try_map_children`, which visits every child of every other type"
)]
fn substitute_type(
    mir: &Mir,
    declared: TypeId,
    resolve: &dyn Fn(Symbol) -> Option<TypeId>,
    unrewritable: Unrewritable,
) -> Option<TypeId> {
    let keep = (unrewritable == Unrewritable::KeepDeclared).then_some(declared);
    let Some(kind) = mir.types.get(declared) else {
        return keep;
    };
    match kind {
        Type::TypeParam { name } => return resolve(*name).or(keep),
        Type::Union(_) if unrewritable == Unrewritable::FailClosed => return None,
        Type::Union(_) if mir.types.is_closed_recursion(declared) => return keep,
        _ => {}
    }
    let rewritten = flatten_packed_rest(
        &mir.types,
        kind.try_map_children(|child| substitute_type(mir, child, resolve, unrewritable))?,
    );
    if rewritten == *kind {
        return Some(declared);
    }
    mir.types.lookup_like(declared, &rewritten).or(keep)
}

/// A function type whose argument list was bound to a tuple (`(...args: A)
/// => R` at `A := (X, Y)`) read as the caller sees it: the positional `(x: X,
/// y: Y) => R`, as TypeScript instantiates it and as the frontend lowers a
/// tuple rest annotation (`docs/design/variadic-callable-generics.md`, Rule
/// A). The callee's own Rust slot keeps the packed `Fn((X, Y))` ABI; the
/// emitter bridges the two (`record_slot_abi::slot_abi_bridge`). Any other
/// type is returned unchanged.
pub(crate) fn flatten_packed_rest(types: &TypeInterner, kind: Type) -> Type {
    let Type::Function(mut function) = kind else {
        return kind;
    };
    let Some(index) = function
        .rest
        .filter(|index| index.checked_add(1) == Some(function.params.len()))
    else {
        return Type::Function(function);
    };
    let Some(Type::Tuple(tuple_elements)) =
        function.params.get(index).and_then(|rest| types.get(*rest))
    else {
        return Type::Function(function);
    };
    let elements = tuple_elements.clone();
    function.params.truncate(index);
    let required = elements
        .iter()
        .take_while(|element| !matches!(types.get(**element), Some(Type::Optional(..))))
        .count();
    function.params.extend(elements);
    function.required_params = Some(index.saturating_add(required));
    function.rest = None;
    Type::Function(function)
}

/// The argument-list parameter a function type's rest slot holds, with its
/// index: `(.., ...args: A) => R` answers `(last, A)` (Rule A of
/// `docs/design/variadic-callable-generics.md`).
pub(crate) fn argument_list_slot(mir: &Mir, function: &FunctionType) -> Option<(usize, Symbol)> {
    let index = function
        .rest
        .filter(|index| index.checked_add(1) == Some(function.params.len()))?;
    match mir.types.get(*function.params.get(index)?) {
        Some(Type::TypeParam { name }) => Some((index, *name)),
        _ => None,
    }
}

/// Whether `ty` holds a function type whose rest slot is an argument list
/// ([`argument_list_slot`]) anywhere.
pub(crate) fn spells_argument_list(mir: &Mir, ty: TypeId) -> bool {
    mir.types.holds(ty, |kind| {
        matches!(kind, Type::Function(function) if argument_list_slot(mir, function).is_some())
    })
}

/// Return whether `actual` is exactly `declared` with `bindings` applied.
///
/// The unforgiving, total counterpart of the evidence-collecting
/// [`match_types`]: that walk deliberately tolerates a mismatch landing in a
/// type-parameter-free subtree, because a `Dict` key that disagrees says nothing
/// about `V`. Here the same tolerance would accept a `Dict<String, T>` parameter
/// receiving a `Dict<Int, Float>` argument and emit E0308, so every component
/// must agree.
pub(crate) fn substitution_matches(
    mir: &Mir,
    declared: TypeId,
    actual: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> bool {
    if substituted_type_id(mir, declared, bindings) == Some(actual) {
        return true;
    }
    // A shorter callback is exact on every position it declares: its leading
    // parameters and return are the slot's under `bindings`, and the call
    // site's arity adapter drops the trailing arguments. An `async` callback
    // at a synchronous slot returning a promise (or the reverse) is exact the
    // same way when it declares every parameter: both are called for a
    // future ([`same_call_protocol`]), and the call site's adapter bridges the
    // two callables.
    let (Some(Type::Function(slot)), Some(Type::Function(callback))) =
        (mir.types.get(declared), mir.types.get(actual))
    else {
        return false;
    };
    let full_arity_async_bridge = slot.is_async != callback.is_async
        && slot.params.len() == callback.params.len()
        && slot.rest == callback.rest
        && slot.mutable_params == callback.mutable_params
        && same_call_protocol(mir, slot, callback);
    (full_arity_async_bridge || callback_accepts_fewer_params(mir, slot, callback))
        && slot
            .params
            .iter()
            .zip(&callback.params)
            .all(|(slot_param, param)| {
                substituted_type_id(mir, *slot_param, bindings) == Some(*param)
            })
        && substituted_type_id(mir, slot.return_ty, bindings) == Some(callback.return_ty)
}

/// Whether `actual`, a callback for the callback slot `declared`, is exact
/// under `bindings` everywhere the slot spells a type parameter. What it
/// returns elsewhere the call site's adapter converts.
///
/// `check<T>(value: T, pred: (item: T) => unknown)` fed `(x: number) => x > 0`
/// pins `T = f64`, and the adapter wraps the boolean.
///
/// `stepIt<T>(mk: () => Iterator<T>, n)` fed `() => nat()` (`nat():
/// Generator<number>`) returns `SmeltGenerator<f64, (), SmeltUnknown>` where
/// the slot reads `SmeltGenerator<T, (), ()>`: `T = f64` is pinned by the
/// yield, the one position that spells it, and the resume type mentions no
/// parameter, so it is no candidate for `T` and the adapter converts it. A
/// position that spells a parameter must still match exactly, so a callback
/// returning `unknown` (which TypeScript widens `T` to) is never carried
/// into a pinned `T` through a conversion.
///
/// The throw channel is no type position either ([`throw_channel_adapts`]):
/// `callIt<T>(mk: () => T)` fed a throwing `() => boom(9)` pins `T = f64`, and
/// the adapter routes the throw through the panic channel
/// (`smelt_panic_throw`) that a non-throwing slot reports throws on, so it
/// reaches the same `catch` with the same value. A callback declaring fewer
/// parameters ([`callback_prefix_convention`]) is padded by the same adapter.
pub(crate) fn callback_matches_where_bound(
    mir: &Mir,
    declared: TypeId,
    actual: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> bool {
    let (Some(Type::Function(slot)), Some(Type::Function(callback))) =
        (mir.types.get(declared), mir.types.get(actual))
    else {
        return false;
    };
    callback_takes_slot(mir, slot, callback, bindings)
        && adapted_return_matches_where_bound(mir, slot.return_ty, callback.return_ty, bindings)
}

/// Whether `callback` is called as its `slot` is, by a call site's adapter, with
/// each parameter it declares at the slot's type under `bindings`.
pub(crate) fn callback_takes_slot(
    mir: &Mir,
    slot: &FunctionType,
    callback: &FunctionType,
    bindings: &CalleeTypeParamBindings,
) -> bool {
    (callback_has_slot_convention(mir, slot, callback)
        || callback_prefix_convention(mir, slot, callback))
        && slot
            .params
            .iter()
            .zip(&callback.params)
            .all(|(slot_param, param)| {
                substituted_type_id(mir, *slot_param, bindings) == Some(*param)
            })
}

/// [`callback_matches_where_bound`] for one returned value: free where the
/// slot spells no type parameter, exact under `bindings` where it does. Two
/// synchronous generators are compared slot by slot
/// (`SmeltGenerator::adapt`).
pub(crate) fn adapted_return_matches_where_bound(
    mir: &Mir,
    declared: TypeId,
    actual: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> bool {
    if !visit_type_params(mir, declared, &mut |_| true)
        || substituted_type_id(mir, declared, bindings) == Some(actual)
    {
        return true;
    }
    let (
        Some(&Type::Generator {
            is_async: false,
            yield_ty: declared_yield,
            return_ty: declared_return,
            next_ty: declared_next,
        }),
        Some(&Type::Generator {
            is_async: false,
            yield_ty: actual_yield,
            return_ty: actual_return,
            next_ty: actual_next,
        }),
    ) = (mir.types.get(declared), mir.types.get(actual))
    else {
        return false;
    };
    [
        (declared_yield, actual_yield),
        (declared_return, actual_return),
        (declared_next, actual_next),
    ]
    .into_iter()
    .all(|(declared_slot, actual_slot)| {
        adapted_return_matches_where_bound(mir, declared_slot, actual_slot, bindings)
    })
}

/// Whether `actual` is a callback declaring a strict prefix of `declared`'s
/// parameters that a call site may pass straight through
/// ([`substitution_matches`]): [`callback_prefix_convention`], and throwing
/// alike ([`throws_alike`]).
///
/// TypeScript accepts `acc => ..` for a `(value: T, index: number) => T`
/// slot, and JavaScript calls it with both arguments.
pub(crate) fn callback_accepts_fewer_params(
    mir: &Mir,
    declared: &FunctionType,
    actual: &FunctionType,
) -> bool {
    callback_prefix_convention(mir, declared, actual) && throws_alike(declared, actual)
}

/// Whether `actual` declares exactly `declared`'s parameter layout, is called
/// the same way ([`same_call_protocol`]) and throws in a way the call site's
/// adapter converts ([`throw_channel_adapts`]): evidence for the slot's type
/// parameters (`match_function_types`, [`callback_matches_where_bound`]).
fn callback_has_slot_convention(mir: &Mir, declared: &FunctionType, actual: &FunctionType) -> bool {
    declared.params.len() == actual.params.len()
        && declared.rest == actual.rest
        && declared.mutable_params == actual.mutable_params
        && same_call_protocol(mir, declared, actual)
        && throw_channel_adapts(declared, actual)
}

/// [`callback_has_slot_convention`] for a callback declaring a strict prefix
/// of the slot's parameters.
///
/// Neither side may pack a rest parameter (positions would stop
/// corresponding), and a mutable (`&mut`) position must agree on every
/// parameter the callback declares.
fn callback_prefix_convention(mir: &Mir, declared: &FunctionType, actual: &FunctionType) -> bool {
    actual.params.len() < declared.params.len()
        && declared.rest.is_none()
        && actual.rest.is_none()
        && same_call_protocol(mir, declared, actual)
        && throw_channel_adapts(declared, actual)
        && actual
            .mutable_params
            .iter()
            .all(|index| declared.mutable_params.contains(index))
        && declared
            .mutable_params
            .iter()
            .filter(|index| **index < actual.params.len())
            .all(|index| actual.mutable_params.contains(index))
}

/// Resolve the static type of an operand without emitter state.
///
/// Shared with the crate-wide generic-safety scan in [`crate::classes`] so the
/// analysis and the matcher agree on how an argument's static type is found.
/// Failure is reported rather than guessed: a field or index projection carries
/// no type of its own here, and a caller local that is absent is a shape the
/// caller must decide about explicitly.
pub(crate) fn operand_type(
    mir: &Mir,
    caller: &MirFunction,
    operand: &Operand,
) -> Result<TypeId, BindingUnsupportedReason> {
    operand_type_in(mir, &caller.locals, caller.language, operand)
}

/// [`operand_type`] in a body with these `locals`, written in `language`.
pub(crate) fn operand_type_in(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    language: smelt_hir::Language,
    operand: &Operand,
) -> Result<TypeId, BindingUnsupportedReason> {
    match operand {
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => locals
            .get(usize::try_from(local.0).unwrap_or(usize::MAX))
            .map(|decl| decl.ty)
            .ok_or(BindingUnsupportedReason::ShapeMismatch),
        Operand::Copy(Place::Field { .. } | Place::Index { .. } | Place::Global { .. })
        | Operand::Move(Place::Field { .. } | Place::Index { .. } | Place::Global { .. }) => {
            Err(BindingUnsupportedReason::ProjectedOperand)
        }
        Operand::Const(constant) => literal_type(mir, language, constant)
            .ok_or(BindingUnsupportedReason::MissingLiteralType),
    }
}

/// Find the interned primitive type represented by a MIR literal in a body
/// written in `language` (a string literal is that language's string type).
pub(crate) fn literal_type(
    mir: &Mir,
    language: smelt_hir::Language,
    constant: &Constant,
) -> Option<TypeId> {
    constant.type_in(&mir.types, language)
}

/// How the unions of a program are stored.
///
/// A plain predicate over unions is one: it knows which have an enum, and none
/// that shares another's.
pub(crate) trait UnionStorage {
    /// Whether `ty` is stored as a generated enum.
    fn is_stored_union(&self, ty: TypeId) -> bool;

    /// The declared union whose enum stores `ty`, at the arguments it does.
    fn enum_instance(&self, _ty: TypeId) -> Option<&crate::union_instances::UnionInstance> {
        None
    }
}

impl<F: Fn(TypeId) -> bool> UnionStorage for F {
    fn is_stored_union(&self, ty: TypeId) -> bool {
        self(ty)
    }
}

/// Return whether an actual argument type is erased in emitted Rust.
///
/// `Unknown` and `Never` render as the tagged `SmeltUnknown` carrier, and a
/// type parameter belonging to some other scope is not a concrete instantiation
/// either, so none of them pins a callee type parameter. A union is erased
/// exactly when the type renderer stores it as the carrier, which
/// `unions` answers for both
/// (`crate::emitter::EmitContext::is_stored_union` during emission): one stored
/// as a generated enum is a type like any other.
///
/// An absent (uninterned) id fails closed the same way; every `LocalDecl::ty`
/// comes from the same interner, so that arm is unreachable in practice.
///
/// This is the single definition of "erased argument" shared by the matcher
/// below and the crate-wide generic-safety scan in [`crate::classes`], so the
/// two cannot drift apart.
pub(crate) fn actual_type_is_erased(mir: &Mir, actual: TypeId, unions: &dyn UnionStorage) -> bool {
    match mir.types.get(actual) {
        Some(Type::Unknown | Type::Never | Type::TypeParam { .. }) | None => true,
        Some(Type::Union(_)) => !unions.is_stored_union(actual),
        Some(_) => false,
    }
}

/// The type parameters one binding pass distinguishes.
struct MatchScope<'a> {
    /// The callee's own parameters: the ones being bound.
    own_params: &'a HashSet<Symbol>,
    /// The caller's real Rust generics: an actual type that is one of them is
    /// a genuine instantiation (`Concrete`), not an erased value.
    caller_generics: &'a HashSet<Symbol>,
    /// How the program's unions are stored.
    unions: &'a dyn UnionStorage,
}

/// Directionally match a declared callee type against one actual caller type,
/// with no caller generics in scope (see [`match_types_in`]).
#[cfg(test)]
fn match_types(
    mir: &Mir,
    declared: TypeId,
    actual: TypeId,
    own_params: &HashSet<Symbol>,
    bindings: &mut CalleeTypeParamBindings,
) {
    let caller_generics = HashSet::new();
    let scope = MatchScope {
        own_params,
        caller_generics: &caller_generics,
        unions: &|ty| crate::union_storage::union_is_concrete(mir, ty, &|_| false),
    };
    match_types_in(mir, declared, actual, &scope, bindings);
}

/// Directionally match a declared callee type against one actual caller type.
fn match_types_in(
    mir: &Mir,
    declared: TypeId,
    actual: TypeId,
    scope: &MatchScope<'_>,
    bindings: &mut CalleeTypeParamBindings,
) {
    let Some(declared_ty) = mir.types.get(declared) else {
        return;
    };
    if let Type::TypeParam { name } = declared_ty
        && scope.own_params.contains(name)
    {
        let caller_generic = matches!(mir.types.get(actual),
            Some(Type::TypeParam { name: actual_name }) if scope.caller_generics.contains(actual_name));
        let observation = if actual_type_is_erased(mir, actual, scope.unions) && !caller_generic {
            TypeParamBinding::Erased
        } else {
            TypeParamBinding::Concrete(actual)
        };
        bindings.observe(*name, observation);
        return;
    }

    let Some(actual_ty) = mir.types.get(actual) else {
        bindings.observe_occurrences(
            mir,
            declared,
            TypeParamBinding::Unsupported(BindingUnsupportedReason::ShapeMismatch),
        );
        return;
    };
    match (declared_ty, actual_ty) {
        (Type::List(left), Type::List(right))
        | (Type::Set(left), Type::Set(right))
        | (Type::Optional(left, _), Type::Optional(right, _))
        | (Type::Future(left), Type::Future(right)) => {
            match_types_in(mir, *left, *right, scope, bindings);
        }
        (Type::Dict(left_key, left_value), Type::Dict(right_key, right_value))
        | (Type::JsMap(left_key, left_value), Type::JsMap(right_key, right_value)) => {
            match_types_in(mir, *left_key, *right_key, scope, bindings);
            match_types_in(mir, *left_value, *right_value, scope, bindings);
        }
        (Type::Tuple(left), Type::Tuple(right)) if left.len() == right.len() => {
            match_type_slices(mir, left, right, scope, bindings);
        }
        (
            Type::Class {
                name: left_name,
                args: left,
            },
            Type::Class {
                name: right_name,
                args: right,
            },
        ) if left_name == right_name && left.len() == right.len() => {
            match_type_slices(mir, left, right, scope, bindings);
        }
        (Type::Function(left), Type::Function(right)) => {
            match_function_types(mir, left, right, scope, bindings);
        }
        (
            Type::Generator {
                is_async: left_async,
                yield_ty: left_yield,
                return_ty: left_return,
                next_ty: left_next,
            },
            Type::Generator {
                is_async: right_async,
                yield_ty: right_yield,
                return_ty: right_return,
                next_ty: right_next,
            },
        ) if left_async == right_async => {
            match_types_in(mir, *left_yield, *right_yield, scope, bindings);
            match_types_in(mir, *left_return, *right_return, scope, bindings);
            match_types_in(mir, *left_next, *right_next, scope, bindings);
        }
        (
            Type::GeneratorResult {
                yield_ty: left_yield,
                return_ty: left_return,
            },
            Type::GeneratorResult {
                yield_ty: right_yield,
                return_ty: right_return,
            },
        ) => {
            match_types_in(mir, *left_yield, *right_yield, scope, bindings);
            match_types_in(mir, *left_return, *right_return, scope, bindings);
        }
        // One enum stores both: its arguments correspond, whatever the order of
        // the arms.
        (Type::Union(_), Type::Union(_))
            if let (Some(own), Some(other)) = (
                scope.unions.enum_instance(declared),
                scope.unions.enum_instance(actual),
            ) && own.generic == other.generic =>
        {
            for (name, argument) in own.arguments() {
                if let Some(passed) = other.argument(name) {
                    match_types_in(mir, argument, passed, scope, bindings);
                }
            }
        }
        // A union that may be absent, passed after a check that it is there.
        (Type::Union(_), Type::Optional(present, _))
            if matches!(mir.types.get(*present), Some(Type::Union(_))) =>
        {
            match_types_in(mir, declared, *present, scope, bindings);
        }
        // A present value fills an optional slot: `Box<T> | null` given a
        // `Box<number>` binds `T = number`.
        (Type::Optional(present, _), _)
            if !matches!(actual_ty, Type::None(_))
                && !actual_type_is_erased(mir, actual, scope.unions) =>
        {
            match_types_in(mir, *present, actual, scope, bindings);
        }
        (Type::Union(_), _) | (_, Type::Union(_)) => bindings.observe_occurrences(
            mir,
            declared,
            TypeParamBinding::Unsupported(BindingUnsupportedReason::Union),
        ),
        _ if declared == actual => {}
        _ => bindings.observe_occurrences(
            mir,
            declared,
            TypeParamBinding::Unsupported(BindingUnsupportedReason::ShapeMismatch),
        ),
    }
}

/// Match corresponding elements of equal-shape type constructors.
fn match_type_slices(
    mir: &Mir,
    declared: &[TypeId],
    actual: &[TypeId],
    scope: &MatchScope<'_>,
    bindings: &mut CalleeTypeParamBindings,
) {
    for (declared_item, actual_item) in declared.iter().zip(actual) {
        match_types_in(mir, *declared_item, *actual_item, scope, bindings);
    }
}

/// Match function types only when their arity and rest layout correspond.
///
/// The throw channel does not break the correspondence where the call site
/// converts it ([`throw_channel_adapts`]).
///
/// A callback that declares FEWER parameters than the slot also corresponds
/// ([`callback_prefix_convention`]): JavaScript calls it with the slot's
/// arguments and it ignores the trailing ones, so its leading parameters and
/// its return are evidence for the slot's (`acc => acc + 'x'` for
/// `(value: T, i: number) => T` pins `T = string`).
///
/// `required_params` (how many arguments a call may not omit) is
/// not compared: it is runtime metadata, not part of either Rust signature,
/// so `(date: Date, value: V) => boolean` and a method value of the same
/// parameter types still bind `V` positionally.
fn match_function_types(
    mir: &Mir,
    declared: &FunctionType,
    actual: &FunctionType,
    scope: &MatchScope<'_>,
    bindings: &mut CalleeTypeParamBindings,
) {
    // An argument list (`(...args: A) => R` with `A` the callee's own) takes a
    // callback of any fixed arity: `A` binds to the tuple of its trailing
    // parameters, which the callee's packed `Fn(A)` slot receives.
    if let Some((index, name)) = argument_list_slot(mir, declared)
        && scope.own_params.contains(&name)
        && actual.rest.is_none()
        && let Some((declared_fixed, _)) = declared.params.split_at_checked(index)
        && let Some((actual_fixed, actual_tail)) = actual.params.split_at_checked(index)
        && declared.is_async == actual.is_async
        && actual.mutable_params.is_empty()
    {
        match_type_slices(mir, declared_fixed, actual_fixed, scope, bindings);
        let tuple_kind = Type::Tuple(actual_tail.to_vec());
        let tuple = mir
            .types
            .lookup(&tuple_kind)
            .unwrap_or_else(|| mir.types.intern_late(tuple_kind));
        // The tuple is exact evidence even where an element is erased: it
        // fixes the callback's arity, `(SmeltUnknown,)` for one erased
        // parameter. Erasing the whole binding instead rendered the list as
        // ONE erased value, which reads as a single argument, not a list.
        bindings.observe(name, TypeParamBinding::Concrete(tuple));
        match_types_in(mir, declared.return_ty, actual.return_ty, scope, bindings);
        return;
    }
    if callback_prefix_convention(mir, declared, actual) {
        let used = declared
            .params
            .get(..actual.params.len())
            .unwrap_or_default();
        match_type_slices(mir, used, &actual.params, scope, bindings);
        match_types_in(mir, declared.return_ty, actual.return_ty, scope, bindings);
        return;
    }
    if !callback_has_slot_convention(mir, declared, actual) {
        for param in &declared.params {
            bindings.observe_occurrences(
                mir,
                *param,
                TypeParamBinding::Unsupported(BindingUnsupportedReason::FunctionShape),
            );
        }
        bindings.observe_occurrences(
            mir,
            declared.return_ty,
            TypeParamBinding::Unsupported(BindingUnsupportedReason::FunctionShape),
        );
        return;
    }
    match_type_slices(mir, &declared.params, &actual.params, scope, bindings);
    match_types_in(mir, declared.return_ty, actual.return_ty, scope, bindings);
}

/// Whether a callback of type `actual` is called the way a slot of type
/// `declared` calls it, so its parameters and return are evidence for the
/// slot's.
///
/// Both synchronous or both `async` is the same protocol. So is an `async`
/// callback at a synchronous slot returning a promise, and the reverse: a
/// caller of either gets a future back and awaits it (`mapAsync<T, R>(xs, f:
/// (x: T) => Promise<R>)` handed `async (s) => s.length`), and the HIR types
/// of both already spell that `Future`. The call site adapts the callable to
/// the slot (`function_shape_adapter`), as for any other shape difference;
/// refusing the match left the slot's `R` unbound and erased the whole call.
fn same_call_protocol(mir: &Mir, declared: &FunctionType, actual: &FunctionType) -> bool {
    declared.is_async == actual.is_async
        || (matches!(mir.types.get(declared.return_ty), Some(Type::Future(_)))
            && matches!(mir.types.get(actual.return_ty), Some(Type::Future(_))))
}

/// Whether a callback of type `actual` throws the way a slot of type
/// `declared` does, as far as binding is concerned.
///
/// Between two callables of one protocol a throwing one returns a `Result`
/// the other does not. An `async` side's `throw` is not part of how it is
/// called: it rejects the future it returns, so across the `async`/future
/// bridge of [`same_call_protocol`] only the synchronous side's throwing
/// counts, and the call site's adapter takes care of it.
fn throws_alike(declared: &FunctionType, actual: &FunctionType) -> bool {
    declared.may_throw == actual.may_throw
        || (declared.is_async != actual.is_async
            && !(if declared.is_async {
                actual.may_throw
            } else {
                declared.may_throw
            }))
}

/// Whether the call site's adapter converts between `declared`'s and
/// `actual`'s throw channels, so a difference there is no shape mismatch.
///
/// A throw is not a type. Between two callables of one sync/async kind, a
/// callback that may throw at a slot whose Rust type cannot (`Fn() -> T`,
/// not `Fn() -> Result<T, _>`) is the slot's shape once the function-shape
/// adapter routes its error through the panic channel a non-throwing callee
/// reports throws on (`smelt_panic_throw`, caught by the `catch_unwind` every
/// `try` around such a call emits); the opposite direction wraps the return
/// in `Ok`. Neither changes a parameter or the return. Across the
/// `async`/future bridge of [`same_call_protocol`], [`throws_alike`] decides.
/// [`substitution_matches`] still asks [`throws_alike`]: it licenses passing
/// the value through with no adapter at all.
fn throw_channel_adapts(declared: &FunctionType, actual: &FunctionType) -> bool {
    declared.is_async == actual.is_async || throws_alike(declared, actual)
}

/// Calls `visit` on each type parameter occurring anywhere inside `ty`, stopping
/// at the first one it answers `true` for.
///
/// One a function type inside `ty` lists as its own
/// ([`smelt_hir::own_params`]) is no parameter of the code that holds the value.
pub(crate) fn visit_type_params(
    mir: &Mir,
    ty: TypeId,
    visit: &mut dyn FnMut(Symbol) -> bool,
) -> bool {
    mir.types.holds(ty, |kind| {
        kind.param()
            .is_some_and(|name| !name.is_own_param() && visit(name))
    })
}

/// The type parameter a `T` or a `T | undefined` is a value of. One a function type
/// lists as its own is erased, so a value of it is none.
pub(crate) fn bare_type_param(mir: &Mir, ty: TypeId) -> Option<Symbol> {
    let payload = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    let Type::TypeParam { name } = mir.types.get(payload)? else {
        return None;
    };
    (!name.is_own_param()).then_some(*name)
}

/// Return whether `name` occurs anywhere inside `ty`.
///
/// Answers without building a set: the crate-wide generic-safety scan asks this
/// once per (function, type parameter, parameter type).
pub(crate) fn type_param_occurs(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    visit_type_params(mir, ty, &mut |param| param == name)
}

/// Collect declared type-parameter names occurring anywhere inside a type.
pub(crate) fn collect_type_param_occurrences(mir: &Mir, ty: TypeId, names: &mut HashSet<Symbol>) {
    visit_type_params(mir, ty, &mut |param| {
        names.insert(param);
        false
    });
}

#[cfg(test)]
mod tests;
