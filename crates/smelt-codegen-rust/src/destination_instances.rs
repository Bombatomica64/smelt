//! Generic calls instantiated at the type their destination asks for.
//!
//! # The rule
//!
//! TypeScript gives `boxed(3)` the type `Box<number>` and then accepts it where
//! a `Box<number | string>` is wanted, because it compares the two by what they
//! hold:
//!
//! ```ts
//! function boxed<T>(value: T): Box<T> { return new Box(value) }
//! const b: Box<number | string> = boxed(3); b.value = "s"
//! ```
//!
//! In Rust they are two types, and turning one into the other copies the
//! object. Nothing but the call has seen this object yet, though, so a hand
//! port writes `boxed::<NumberOrString>(..)`: the call builds the object at the
//! wider type at once. [`instance_at_destination`] is that decision, for a call
//! whose result goes to one place:
//!
//! - every argument whose parameter spells the widened `T` **enters by
//!   wrapping**: it is a plain value (a number, a string, an absent value, a
//!   union or optional of those) put into the union or the optional. The
//!   callee cannot tell that from the narrower call, since it only knows its
//!   `T`. An argument that is an object, or a parameter holding `T` inside
//!   something else (`T[]`, `Box<T>`, a callback), keeps the call as it was;
//! - every use of `T` is widened together, `pair(3, 4)` into `Pair<number |
//!   string>` passing two unions;
//! - the wider type satisfies the bound `T` is declared with.
//!
//! The call's own type arguments stay what the checker resolved (`number`).
//! The widening is a separate answer of the call's decision
//! (`emitter::call_decision`), made from types alone.
//!
//! # Requirements
//!
//! Behavior: the destination and everything it is handed to are the one object
//! the callee built, so a write of the other arm through any of them is seen by
//! all. Type preservation: the call's result has its destination's type, with
//! no conversion between.
//!
//! [`settle_destination_instances`] gives the temporary such a call writes the
//! type of the place it goes to. A program with no such call keeps its exact
//! emission.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the decision is shared with the emitter"
)]

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use smelt_hir::{Language, Symbol, Type, TypeArgumentValue, TypeArguments, TypeId};
use smelt_mir::{
    BodyOwner, Callee, HirOrigin, LocalId, Mir, MirBody, MirFunction, Operand, Rvalue, Statement,
    Terminator,
};

use crate::classify::{SlotOwner, for_each_operand_flow};
use crate::generic_bindings::{
    CalleeTypeParamBindings, TypeParamBinding, collect_bindings_from_types_in_scope, injects,
    operand_type_in, substituted_type_id_interning, type_param_occurs,
};

/// Why a call whose destination asks for a wider instance keeps its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KeptInstance {
    /// An argument for a widened type parameter is an object, which would be
    /// wrapped or rebuilt as something else.
    ObjectArgument,
    /// A parameter holds the type parameter inside another type (`T[]`,
    /// `Box<T>`, a callback).
    InsideAnotherType,
    /// A parameter that spells it takes no argument here, or packs several.
    NoArgument,
    /// An argument has no place in the wider type.
    DoesNotEnter,
    /// The wider type does not satisfy the parameter's bound.
    Bound,
    /// The wider type has an erased part.
    Erased,
    /// The wider type holds `null` and an argument may be `null`: a callee that
    /// erases its `T` could not tell it from `undefined`.
    NullArgument,
}

impl KeptInstance {
    /// The reason in words, for the attribution report.
    pub(crate) const fn reason(self) -> &'static str {
        match self {
            Self::ObjectArgument => "an argument is an object, not a value to wrap",
            Self::InsideAnotherType => "a parameter holds it inside another type",
            Self::NoArgument => "a parameter that spells it has no argument of its own",
            Self::DoesNotEnter => "an argument has no place in the wider type",
            Self::Bound => "the wider type does not satisfy its bound",
            Self::Erased => "the wider type has an erased part",
            Self::NullArgument => "an argument may be null, which its erased value cannot tell",
        }
    }
}

/// A call as [`instance_at_destination`] reads it.
#[derive(Clone, Copy)]
pub(crate) struct DestinedCall<'call> {
    /// The function called.
    pub(crate) function: &'call MirFunction,
    /// The type of each argument, a method's receiver first; `None` where it is
    /// not known.
    pub(crate) args: &'call [Option<TypeId>],
    /// The type arguments the source's checker resolved.
    pub(crate) stated: &'call TypeArguments,
    /// The language of the body that calls.
    pub(crate) language: Language,
    /// The type parameters of that body.
    pub(crate) spelled: &'call HashSet<Symbol>,
}

/// What each type parameter of `call`'s callee is when the call is instantiated
/// at `destination`: the ones the destination has wider than the call states,
/// with the wider type.
///
/// Empty when the destination asks for nothing wider: it is the call's own
/// type, takes it by wrapping, or is no instance of what the callee returns.
///
/// # Errors
///
/// The reason the call keeps its own instance, where the destination asks for
/// a wider one.
pub(crate) fn instance_at_destination(
    mir: &Mir,
    call: DestinedCall<'_>,
    destination: TypeId,
) -> Result<Vec<(Symbol, TypeId)>, KeptInstance> {
    let wider = wider_arguments(mir, call, destination);
    for (name, wide) in &wider {
        let def = mir
            .own_type_params(call.function)
            .iter()
            .find(|param| param.name == *name);
        if holds_erased(mir, *wide, call.spelled) {
            return Err(KeptInstance::Erased);
        }
        if let Some(bound) = def.and_then(|param| param.constraint)
            && !satisfies(mir, call.language, *wide, bound)
        {
            return Err(KeptInstance::Bound);
        }
    }
    let bindings = bound_to(&wider);
    for (index, param) in call.function.params.iter().enumerate() {
        let Some(declared) = local_type(call.function, *param) else {
            return Err(KeptInstance::NoArgument);
        };
        let mentioned: Vec<&(Symbol, TypeId)> = wider
            .iter()
            .filter(|(name, _)| type_param_occurs(mir, declared, *name))
            .collect();
        if mentioned.is_empty() {
            continue;
        }
        if mentioned
            .iter()
            .any(|(name, _)| !wraps(mir, declared, *name))
        {
            return Err(KeptInstance::InsideAnotherType);
        }
        let packed = call.function.rest == Some(index);
        let Some(Some(arg)) = call.args.get(index).filter(|_| !packed) else {
            return Err(KeptInstance::NoArgument);
        };
        let slot = substituted_type_id_interning(mir, declared, &bindings);
        if slot == Some(*arg) {
            continue;
        }
        if !is_plain_value(mir, *arg) {
            return Err(KeptInstance::ObjectArgument);
        }
        if !slot.is_some_and(|wanted| injects(mir, call.language, *arg, wanted)) {
            return Err(KeptInstance::DoesNotEnter);
        }
        if mentioned.iter().any(|(_, wide)| holds_null(mir, *wide)) && holds_null(mir, *arg) {
            return Err(KeptInstance::NullArgument);
        }
    }
    Ok(wider)
}

/// The type arguments `destination` gives `call`'s callee that are not the ones
/// the call states.
pub(crate) fn wider_arguments(
    mir: &Mir,
    call: DestinedCall<'_>,
    destination: TypeId,
) -> Vec<(Symbol, TypeId)> {
    let params = mir.own_type_params(call.function);
    let declared = call.function.return_ty;
    // A bare `T` returned is a value, which its destination wraps.
    if params.is_empty() || matches!(mir.types.get(declared), Some(Type::TypeParam { .. })) {
        return Vec::new();
    }
    let returned: Vec<Symbol> = params
        .iter()
        .map(|param| param.name)
        .filter(|name| type_param_occurs(mir, declared, *name))
        .collect();
    if returned.is_empty() {
        return Vec::new();
    }
    let stated = call.stated.for_params(params, &mir.types, &mir.symbols);
    let narrow: Vec<(Symbol, TypeId)> = returned
        .iter()
        .filter_map(|name| match stated.of(*name)? {
            TypeArgumentValue::Resolved(ty) => Some((*name, mir.types.settled(ty))),
            TypeArgumentValue::Unresolved(_) => None,
        })
        .collect();
    // Nothing is wider than an erased type: the destination asserts one there
    // (`flat(value) as R[]`).
    if narrow.len() != returned.len()
        || narrow
            .iter()
            .any(|(_, ty)| holds_erased(mir, *ty, call.spelled))
    {
        return Vec::new();
    }
    let own = substituted_type_id_interning(mir, declared, &bound_to(&narrow));
    if own.is_none_or(|instance| injects(mir, call.language, instance, destination)) {
        return Vec::new();
    }
    let mut instances = instances_in(mir, destination)
        .into_iter()
        .filter_map(|candidate| {
            let bindings = collect_bindings_from_types_in_scope(
                mir,
                &returned,
                &[declared],
                &[Some(candidate)],
                call.spelled,
                &|_| false,
            );
            let found = returned
                .iter()
                .map(|name| match bindings.get(*name)? {
                    TypeParamBinding::Concrete(ty) => Some((*name, ty)),
                    TypeParamBinding::Unbound
                    | TypeParamBinding::Erased
                    | TypeParamBinding::Conflict { .. }
                    | TypeParamBinding::Unsupported(_) => None,
                })
                .collect::<Option<Vec<_>>>()?;
            (substituted_type_id_interning(mir, declared, &bindings) == Some(candidate))
                .then_some(found)
        });
    let (Some(found), None) = (instances.next(), instances.next()) else {
        return Vec::new();
    };
    found
        .into_iter()
        .filter(|(name, ty)| {
            !narrow
                .iter()
                .any(|(param, resolved)| param == name && resolved == ty)
        })
        .collect()
}

/// The types a value put into `slot` may have there: `slot` itself, and the
/// types it holds as an optional or a union.
fn instances_in(mir: &Mir, slot: TypeId) -> Vec<TypeId> {
    let mut found = vec![slot];
    match mir.types.get(slot) {
        Some(Type::Optional(inner, _)) => found.extend(instances_in(mir, *inner)),
        Some(Type::Union(arms)) => found.extend(arms.iter().copied()),
        _ => {}
    }
    found
}

/// The binding map giving each parameter its type.
fn bound_to(arguments: &[(Symbol, TypeId)]) -> CalleeTypeParamBindings {
    let mut bindings = CalleeTypeParamBindings::all_erased(arguments.iter().map(|(name, _)| *name));
    for (name, ty) in arguments {
        bindings.state(*name, *ty);
    }
    // Only the callee's other parameters are left out: they stay as declared.
    bindings
}

/// The declared type of `local` of `function`.
fn local_type(function: &MirFunction, local: LocalId) -> Option<TypeId> {
    function.body().local_decl(local).map(|decl| decl.ty)
}

/// Whether `ty` holds the type parameter `name` only as itself, or as what an
/// optional or a union of it is.
fn wraps(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    match mir.types.get(ty) {
        Some(Type::TypeParam { .. }) => true,
        Some(Type::Optional(inner, _)) => wraps(mir, *inner, name),
        Some(Type::Union(arms)) => arms.iter().all(|arm| wraps(mir, *arm, name)),
        _ => !type_param_occurs(mir, ty, name),
    }
}

/// Whether a value of `ty` is a plain value, which has no identity a wrapper
/// could hide.
fn is_plain_value(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
            | Type::None(_),
        ) => true,
        Some(Type::Optional(inner, _)) => is_plain_value(mir, *inner),
        Some(Type::Union(arms)) => arms.iter().all(|arm| is_plain_value(mir, *arm)),
        _ => false,
    }
}

/// Whether `null` is a value of `ty` itself.
fn holds_null(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::None(absence)) => *absence == smelt_hir::Absence::Null,
        Some(Type::Optional(inner, absence)) => {
            *absence == smelt_hir::Absence::Null || holds_null(mir, *inner)
        }
        Some(Type::Union(arms)) => arms.iter().any(|arm| holds_null(mir, *arm)),
        _ => false,
    }
}

/// Whether some part of `ty` is erased in a body that spells `spelled`.
fn holds_erased(mir: &Mir, ty: TypeId, spelled: &HashSet<Symbol>) -> bool {
    match mir.types.get(ty) {
        None | Some(Type::Unknown | Type::Never | Type::IndexedAccess { .. }) => true,
        Some(Type::TypeParam { name }) => !spelled.contains(name),
        Some(Type::Union(_)) => !crate::union_storage::union_is_concrete(mir, ty, &|_| false),
        Some(Type::Class { name, .. }) if crate::classes::class_name_renders_erased(mir, *name) => {
            true
        }
        Some(kind) => kind
            .children()
            .any(|child| holds_erased(mir, child, spelled)),
    }
}

/// Whether every value of `wide` is one of `bound`, the bound a type parameter
/// is declared with.
fn satisfies(mir: &Mir, language: Language, wide: TypeId, bound: TypeId) -> bool {
    match (mir.types.get(wide), mir.types.get(bound)) {
        (_, Some(Type::Unknown)) => true,
        (Some(Type::Union(arms)), Some(Type::PropKey)) => {
            arms.iter().all(|arm| satisfies(mir, language, *arm, bound))
        }
        (Some(kind), Some(Type::PropKey)) => matches!(
            kind,
            Type::String | Type::Float | Type::Int | Type::Symbol | Type::PropKey
        ),
        _ => injects(mir, language, wide, bound),
    }
}

/// The one place the value in `local` goes to in `body`: the type of the slot
/// every read of it hands it to. `None` for a source binding, and for a value
/// something else reads.
pub(crate) fn destination_of(
    mir: &Mir,
    body: MirBody<'_>,
    return_ty: TypeId,
    local: LocalId,
) -> Option<TypeId> {
    let slots = destinations(mir, body, return_ty);
    body.view()
        .is_temp(local)
        .then(|| slots.get(&local).copied())?
}

/// [`destination_of`] for every temporary of `body` that has one.
fn destinations(mir: &Mir, body: MirBody<'_>, return_ty: TypeId) -> HashMap<LocalId, TypeId> {
    let mut slots: HashMap<LocalId, Vec<TypeId>> = HashMap::new();
    let mut hand = |operand: &Operand, slot: TypeId| {
        if let Some(local) = operand.local() {
            slots.entry(local).or_default().push(slot);
        }
    };
    for_each_operand_flow(
        mir,
        (body.locals, body.blocks),
        return_ty,
        true,
        |operand, slot, owner| {
            if owner == SlotOwner::Body || !spells_a_param(mir, slot) {
                hand(operand, slot);
            }
        },
    );
    // A generic callee's parameter, at the types the call states.
    for block in body.blocks {
        let Some(Terminator::Call {
            callee: Callee::Static(target, stated),
            args,
            ..
        }) = &block.terminator
        else {
            continue;
        };
        let Some(function) = mir.function(*target) else {
            continue;
        };
        let params = mir.own_type_params(function);
        let aligned = stated.for_params(params, &mir.types, &mir.symbols);
        let resolved: Vec<(Symbol, TypeId)> = params
            .iter()
            .filter_map(|param| match aligned.of(param.name)? {
                TypeArgumentValue::Resolved(ty) => Some((param.name, mir.types.settled(ty))),
                TypeArgumentValue::Unresolved(_) => None,
            })
            .collect();
        let bindings = bound_to(&resolved);
        let own: HashSet<Symbol> = resolved.iter().map(|(name, _)| *name).collect();
        for (operand, param) in args.iter().zip(&function.params) {
            if let Some(declared) = local_type(function, *param)
                && spells_a_param(mir, declared)
                && crate::generic_bindings::type_mentions_only_params(mir, declared, &own)
                && let Some(slot) = substituted_type_id_interning(mir, declared, &bindings)
            {
                hand(operand, slot);
            }
        }
    }
    let reads = body.view().read_counts();
    slots
        .into_iter()
        .filter_map(|(local, handed)| {
            let (first, rest) = handed.split_first()?;
            (reads.get(&local) == Some(&handed.len()) && rest.iter().all(|slot| slot == first))
                .then_some((local, *first))
        })
        .collect()
}

/// Whether `ty` spells any type parameter.
fn spells_a_param(mir: &Mir, ty: TypeId) -> bool {
    let mut names = HashSet::new();
    crate::generic_bindings::collect_type_param_occurrences(mir, ty, &mut names);
    !names.is_empty()
}

/// The search for the temporaries of one body that take their destination's
/// type.
struct Search<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// Its language.
    language: Language,
    /// The type parameters it spells.
    spelled: &'mir HashSet<Symbol>,
}

impl Search<'_> {
    /// The temporaries to retype so that `local` holds a value of a type in
    /// `slot`, with their types, `local`'s last; `None` when one of the values
    /// written to it does not become one.
    fn retyped(&self, local: LocalId, slot: TypeId) -> Option<Vec<(LocalId, TypeId)>> {
        let view = self.body.view();
        if !view.is_temp(local) {
            return None;
        }
        let mut found = Vec::new();
        let mut instance = None;
        let mut settle = |ty: TypeId| *instance.get_or_insert(ty) == ty;
        for block in self.body.blocks {
            for statement in &block.statements {
                if statement.defs() != Some(local) {
                    continue;
                }
                // One of several values the temporary may hold (`c ? a : b`).
                let Statement::Assign {
                    value: Rvalue::Use(operand),
                    ..
                } = statement
                else {
                    return None;
                };
                let source = operand.local()?;
                if view.read_count(source) != 1 {
                    return None;
                }
                let inner = self.retyped(source, slot)?;
                if !settle(inner.last()?.1) {
                    return None;
                }
                found.extend(inner);
            }
            if let Some(terminator) = &block.terminator
                && terminator.defs() == Some(local)
            {
                let Terminator::Call {
                    callee: Callee::Static(target, stated),
                    args,
                    ..
                } = terminator
                else {
                    return None;
                };
                let (inner, ty) = self.call_at(self.mir.function(*target)?, args, stated, slot)?;
                if !settle(ty) {
                    return None;
                }
                found.extend(inner);
            }
        }
        found.push((local, instance?));
        Some(found)
    }

    /// The type `function(args)` has when it is instantiated for `slot`, with
    /// the temporaries among its arguments that take a new type for it.
    fn call_at(
        &self,
        function: &MirFunction,
        args: &[Operand],
        stated: &TypeArguments,
        slot: TypeId,
    ) -> Option<(Vec<(LocalId, TypeId)>, TypeId)> {
        let mut types: Vec<Option<TypeId>> = args
            .iter()
            .map(|arg| operand_type_in(self.mir, self.body.locals, self.language, arg).ok())
            .collect();
        let call = |known: &[Option<TypeId>]| {
            let destined = DestinedCall {
                function,
                args: known,
                stated,
                language: self.language,
                spelled: self.spelled,
            };
            (
                wider_arguments(self.mir, destined, slot),
                instance_at_destination(self.mir, destined, slot),
            )
        };
        let (wider, _) = call(&types);
        let bindings = bound_to(&wider);
        // A call among the arguments is instantiated for its parameter, as
        // `boxed(boxed(3))` for a `Box<Box<number | string>>`.
        let mut found = Vec::new();
        for ((arg, param), ty) in args.iter().zip(&function.params).zip(&mut types) {
            let declared = local_type(function, *param)?;
            if let Some(source) = arg.local()
                && wider
                    .iter()
                    .any(|(name, _)| type_param_occurs(self.mir, declared, *name))
                && !ty.is_some_and(|own| is_plain_value(self.mir, own))
                && let Some(wanted) = substituted_type_id_interning(self.mir, declared, &bindings)
                && Some(wanted) != *ty
                && self.body.view().read_count(source) == 1
                && let Some(inner) = self.retyped(source, wanted)
            {
                *ty = inner.last().map(|(_, instance)| *instance);
                found.extend(inner);
            }
        }
        let (_, decided) = call(&types);
        let widened = decided.ok().filter(|arguments| !arguments.is_empty())?;
        let mut all = bound_to(&widened);
        for param in self.mir.own_type_params(function) {
            if let (None, Some(TypeArgumentValue::Resolved(ty))) = (
                all.get(param.name),
                stated
                    .for_params(
                        self.mir.own_type_params(function),
                        &self.mir.types,
                        &self.mir.symbols,
                    )
                    .of(param.name),
            ) {
                all.declare_erased([param.name]);
                all.state(param.name, self.mir.types.settled(ty));
            }
        }
        let ty = substituted_type_id_interning(self.mir, function.return_ty, &all)?;
        Some((found, ty))
    }
}

/// Every temporary of the program that takes its destination's type.
fn retyped_temporaries(mir: &Mir) -> Vec<(BodyOwner, LocalId, TypeId)> {
    let mut found = Vec::new();
    let nothing = HashSet::new();
    for body in mir.bodies() {
        let calls_generic = body.blocks.iter().any(|block| {
            matches!(&block.terminator, Some(Terminator::Call { callee: Callee::Static(target, _), dest, .. })
                if body.view().is_temp(*dest)
                    && mir.function(*target).is_some_and(|function| !mir.own_type_params(function).is_empty()))
        });
        if !calls_generic {
            continue;
        }
        let (return_ty, language, spelled) = match body.owner {
            BodyOwner::Function(id) => match mir.function(id) {
                Some(function) => (
                    function.return_ty,
                    function.language,
                    Cow::Owned(spelled_in(mir, function)),
                ),
                None => continue,
            },
            BodyOwner::Closure(id) => match mir.closure(id) {
                Some(closure) => (closure.return_ty, closure.language, Cow::Borrowed(&nothing)),
                None => continue,
            },
        };
        let search = Search {
            mir,
            body,
            language,
            spelled: &spelled,
        };
        for (local, slot) in destinations(mir, body, return_ty) {
            for (temp, ty) in search.retyped(local, slot).into_iter().flatten() {
                found.push((body.owner, temp, ty));
            }
        }
    }
    found
}

/// The type parameters `function`'s body can spell: its own and its class's.
fn spelled_in(mir: &Mir, function: &MirFunction) -> HashSet<Symbol> {
    let class = match function.origin {
        HirOrigin::ClassMethod { class, .. } | HirOrigin::ClassConstructor { class, .. } => {
            crate::classes::find_class(mir, class)
        }
        HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. } => None,
    };
    function
        .type_params
        .iter()
        .chain(class.into_iter().flat_map(|declared| &declared.type_params))
        .map(|param| param.name)
        .collect()
}

/// Give the temporary each such call writes the type of its destination
/// (module docs). Idempotent.
pub fn settle_destination_instances(mir: &mut Mir) {
    for (owner, local, ty) in retyped_temporaries(mir) {
        let locals = match owner {
            BodyOwner::Function(id) => mir
                .functions
                .get_mut(id.index())
                .map(|function| &mut function.locals),
            BodyOwner::Closure(id) => mir
                .closures
                .get_mut(id.index())
                .map(|closure| &mut closure.locals),
        };
        if let Some(decl) =
            locals.and_then(|decls| decls.get_mut(usize::try_from(local.0).unwrap_or(usize::MAX)))
        {
            decl.ty = ty;
        }
    }
}

/// `mir` with its calls' destinations settled: borrowed when nothing changes.
pub(crate) fn settled(mir: &Mir) -> Cow<'_, Mir> {
    if retyped_temporaries(mir).is_empty() {
        return Cow::Borrowed(mir);
    }
    let mut copy = mir.clone();
    settle_destination_instances(&mut copy);
    Cow::Owned(copy)
}
