//! Which type parameters of a free function lift to real Rust generics.
//!
//! A hand-written port keeps `T` generic where it can. This analysis answers,
//! from MIR alone, where the emitted Rust can do the same: a parameter lifts when
//! the body only moves it, reaches a bound through the generated trait, or is
//! inferable through a callback at every call site. `EmitContext` runs it before
//! any body renders, so the definition and every call site agree on the shape.
//!
//! "Only moves" is judged per operand AND per place: a place that projects a
//! member off a value of the bare parameter type (`obj[key]`, `obj.name` with
//! `obj: T`) reads or writes into that `T` in every position, including the
//! operand of a `return` ([`place_projects_into_type_param`]). Requirements:
//! such a function still compiles and behaves as the source does (the member
//! lookup runs on the erased carrier), and a read off a container OF `T` keeps
//! its `T` generic.
//!
//! A scalar inspection of one bare `T` value (`x == null`, `typeof x`, `!x`,
//! `if (x)`) is not an inspection in this sense: it is answered on an erased
//! copy and leaves `T` opaque. The rule and its requirements are in
//! [`crate::generic_inspection`].
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter shards"
)]

use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, FuncId, LocalDecl, LocalId, Mir, MirFunction, Operand, Place, Rvalue, Statement,
    Terminator,
};

use crate::{
    EmitError,
    bound_traits::BoundTraitPlan,
    generic_bindings,
    generic_elision::TypeParamElision,
    id_index,
    missing_elements::MissingElements,
    record_keys::{KEY_BOUNDS, RecordKeys},
};

/// What the lifting asks of the whole program, each computed on first ask.
#[derive(Debug, Default)]
pub(crate) struct LiftingFacts {
    /// Per function, whether a call site passes an erased argument at a bare
    /// type-parameter position. Every call site asks about its callee, and the
    /// answer scans the callee's callers, so it is computed once per function.
    erased_arguments: RefCell<HashMap<FuncId, bool>>,
    /// The functions that may hand back a missing value.
    missing: OnceCell<MissingElements>,
    /// The type parameters that stand only for record keys.
    record_keys: RecordKeys,
}

impl LiftingFacts {
    /// The facts of `mir`.
    pub(crate) fn of(mir: &Mir) -> Self {
        Self {
            record_keys: RecordKeys::of(mir),
            ..Self::default()
        }
    }

    /// The type parameters that stand only for record keys.
    pub(crate) const fn record_keys(&self) -> &RecordKeys {
        &self.record_keys
    }

    /// Whether `name` keys a map in `function` that the bounds of a lifted type
    /// parameter cannot support. One that keys a record carries its own bounds
    /// ([`crate::record_keys`]).
    pub(crate) fn blocked_by_map_key(
        &self,
        mir: &Mir,
        function: &MirFunction,
        name: Symbol,
    ) -> bool {
        !self.record_keys.contains(name) && type_param_used_as_map_key(mir, function, name)
    }

    /// The program's functions that may hand back a missing value.
    pub(crate) fn missing(&self, mir: &Mir) -> &MissingElements {
        self.missing.get_or_init(|| MissingElements::of(mir))
    }
}

/// Whether `place` projects a field or an index off a local whose type is the
/// bare type parameter `name`, or an optional of it.
///
/// Behavioral requirement: a member of a `T` value is found by a run-time
/// lookup on the value (JavaScript `obj[key]`), which only the erased carrier
/// answers; a lifted `T` is opaque, so a body holding such a place must not
/// lift `name`. Type-preservation requirement: the rule looks at the BASE
/// local's own type only, so `items[i]` with `items: T[]` (a container read
/// that yields a `T`) is not affected and keeps its `T`.
pub(crate) fn place_projects_into_type_param(
    mir: &Mir,
    locals: &[LocalDecl],
    place: &Place,
    name: Symbol,
) -> bool {
    let (Place::Field { base, .. } | Place::Index { base, .. }) = place else {
        return false;
    };
    let Some(decl) = id_index(base.0, "local index does not fit usize")
        .ok()
        .and_then(|index| locals.get(index))
    else {
        return false;
    };
    let payload = match mir.types.get(decl.ty) {
        Some(Type::Optional(inner, _)) => *inner,
        _ => decl.ty,
    };
    matches!(mir.types.get(payload), Some(Type::TypeParam { name: found }) if *found == name)
}

/// Whether `operand` is the absent value (`none`, `undefined`).
pub(crate) const fn is_absent_constant(operand: &Operand) -> bool {
    matches!(
        operand,
        Operand::Const(smelt_mir::Constant::None | smelt_mir::Constant::Undefined)
    )
}

/// Whether `ty` is the erased carrier itself (`unknown`, `any`), possibly
/// optional.
pub(crate) fn type_is_erased_whole(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Unknown) => true,
        Some(Type::Optional(inner, _)) => matches!(mir.types.get(*inner), Some(Type::Unknown)),
        _ => false,
    }
}

/// Whether `ty` holds the erased carrier anywhere inside it.
pub(crate) fn type_mentions_unknown(mir: &Mir, ty: TypeId) -> bool {
    let mut pending = vec![ty];
    let mut seen = HashSet::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(current) {
            continue;
        }
        match mir.types.get(current) {
            Some(Type::Unknown) => return true,
            Some(other) => pending.extend(other.children()),
            None => {}
        }
    }
    false
}

/// Whether `ty` holds the erased carrier anywhere inside it, a Python value of
/// no static type (a `T` enters one through its bound too), or a type
/// parameter other than `own` (another generic's parameter, as a generic
/// function VALUE carries: it reaches this body through an adapter, never
/// as `own`).
pub(crate) fn type_mentions_erasure(mir: &Mir, ty: TypeId, own: Symbol) -> bool {
    let mut pending = vec![ty];
    let mut seen = HashSet::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(current) {
            continue;
        }
        match mir.types.get(current) {
            Some(Type::Unknown | Type::PyValue) => return true,
            Some(Type::TypeParam { name }) if *name != own => return true,
            Some(other) => pending.extend(other.children()),
            None => {}
        }
    }
    false
}

/// The type parameters of `function` that its signature and its call sites let
/// be Rust generics. Whether the body keeps each one opaque is a separate
/// question ([`crate::type_param_uses`]).
///
/// A type parameter qualifies when EVERY condition below holds for it; the
/// others erase alone and lower through the same path as those of an erased
/// function. Two gates are function-wide and erase them all at once:
/// `called_with_erased_type_param_argument` and
/// `callback_only_params_are_pinned_at_every_call_site`.
/// - **a bound that renders**: a constrained parameter needs a generated trait
///   that every use and every call site can go through
///   ([`bounded_type_param_liftable`]);
/// - **a source**: Rust infers it from an argument ([`is_inferable`]), or each
///   call names it ([`is_named_by_calls`]). A parameter with neither is `E0283`;
/// - **callbacks the renderer can express**
///   ([`callback_occurrences_are_liftable`]).
///
/// `owned_callback_params` is the emitter's own ownership fixpoint
/// (`emitter::compute_owned_callback_params`), threaded in so the gate and the
/// renderer cannot grow two notions of "owned callback".
pub(crate) fn signature_type_params(
    mir: &Mir,
    function: &MirFunction,
    owned_callback_params: &HashSet<(FuncId, LocalId)>,
    bounds: &BoundTraitPlan,
    elision: &TypeParamElision,
    facts: &LiftingFacts,
) -> HashSet<Symbol> {
    if function.type_params.is_empty() {
        return HashSet::new();
    }

    if called_with_erased_type_param_argument_memoized(mir, function, facts)
        || !callback_only_params_are_pinned_at_every_call_site(
            mir,
            function,
            owned_callback_params,
            elision,
        )
    {
        return HashSet::new();
    }

    function
        .type_params
        .iter()
        .filter(|type_param| {
            // A constrained parameter erases, but only it, unless its bound is a
            // class or interface with a generated trait that every use and every
            // call site can go through (see `bounded_type_param_liftable`).
            if !constraint_admits_lift(mir, function, type_param, bounds) {
                return false;
            }
            let name = type_param.name;
            // Rust infers the parameter from an argument, or the call names it.
            (is_inferable(mir, function, owned_callback_params, elision, name)
                || is_named_by_calls(mir, function, owned_callback_params, name))
                // ... and every callback position it *also* occupies must be one
                // the renderer can express (§4.4). This stays ANDed onto BOTH
                // branches: it is the renderability rule and applies to every
                // occurrence, however the parameter got inferred.
                && callback_occurrences_are_liftable(mir, function, owned_callback_params, name)
        })
        .map(|type_param| type_param.name)
        .collect()
}

/// Whether rustc infers the type parameter `name` of `function` from the
/// arguments of a call: it is in a plain value parameter (`T`, `T[]`,
/// `Option<T>`), or in a callback emitted as `&F{n}` with an `F{n}: Fn(..) +
/// ?Sized` bound, which rustc infers through from the closure's own type.
///
/// The callback half calls the renderer's own eligibility predicate, so a
/// parameter is only inferable through a callback that really carries an `Fn`
/// bound.
fn is_inferable(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    elision: &TypeParamElision,
    name: Symbol,
) -> bool {
    let directly = function.params.iter().any(|param| {
        id_index(param.0, "local index does not fit usize")
            .ok()
            .and_then(|index| function.locals.get(index))
            .is_some_and(|local| type_param_preserved_in_emitted_type(mir, elision, local.ty, name))
    });
    directly
        || type_param_inferable_through_callback(mir, function, owned, elision, name).is_some()
        || type_param_inferable_through_argument_list_callback(mir, function, owned, elision, name)
}

/// Whether a call of `function` can name its type parameter `name`
/// (`gather::<Parcel>(..)`): `function` is called by its path, and its Rust
/// signature spells the parameter ([`is_spelled_in`]).
///
/// One that no argument decides may still not be named:
///
/// - an argument list (`own_argument_lists`), which is a tuple or nothing: a
///   call that does not know it could only name one erased argument;
/// - one a callback's answer is only claimed to be of
///   ([`crate::claimed_params::claims_an_answer`]). Naming the type would
///   convert the answer to it, which loses what does not fit there;
/// - one in a union that a container holds ([`holds_a_union_of`]).
fn is_named_by_calls(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    name: Symbol,
) -> bool {
    let has_path = matches!(
        function.origin,
        smelt_mir::HirOrigin::Body(_) | smelt_mir::HirOrigin::ClassStaticMethod { .. }
    );
    let in_params = || {
        function.params.iter().any(|param| {
            let Some(local) = function.locals.get(param.index()) else {
                return false;
            };
            // A borrowed callback is a generic `F{n}: Fn(..) -> T`, whatever
            // its argument list is.
            if let Some(Type::Function(callback)) = mir.types.get(local.ty)
                && !owned.contains(&(function.id, *param))
            {
                return Type::Function(callback.clone())
                    .children()
                    .any(|part| is_spelled_in(mir, part, name));
            }
            is_spelled_in(mir, local.ty, name)
        })
    };
    has_path
        && (is_spelled_in(mir, function.return_ty, name) || in_params())
        && !own_argument_lists(mir, function).contains(&name)
        && !crate::claimed_params::claims_an_answer(mir, function, name)
        && !holds_a_union_of(mir, function, name)
}

/// Whether a container that `function` takes or gives holds a union with the
/// type parameter `name`: the `items` of `put<T>(items: (T | string)[])`.
///
/// The caller's list holds an enum of its own (`number | string`), so the call
/// would hand over a converted copy, and what the function stores there would
/// not reach the caller. Erased, the two are views of one list.
fn holds_a_union_of(mir: &Mir, function: &MirFunction, name: Symbol) -> bool {
    let taken = function
        .params
        .iter()
        .filter_map(|param| function.locals.get(param.index()));
    taken
        .map(|local| local.ty)
        .chain([function.return_ty])
        .any(|ty| is_in_a_held_union(mir, ty, name))
}

/// Whether `ty` has a container whose items are, or hold, a union that mentions
/// `name`.
fn is_in_a_held_union(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    let mentions_in_union = |held: TypeId| {
        let is_union = matches!(mir.types.get(held_type(mir, held)), Some(Type::Union(_)));
        is_union && generic_bindings::type_param_occurs(mir, held, name)
    };
    match mir.types.get(ty) {
        Some(kind @ (Type::List(_) | Type::Set(_) | Type::Dict(..))) => kind
            .children()
            .any(|held| mentions_in_union(held) || is_in_a_held_union(mir, held, name)),
        // A callable is no container: what it takes and gives is converted at
        // each of its calls.
        Some(Type::Function(_)) | None => false,
        Some(kind) => kind
            .children()
            .any(|part| is_in_a_held_union(mir, part, name)),
    }
}

/// Whether the Rust type of a value of type `ty` spells the type parameter
/// `name`. The callable that takes any arguments is one Rust type, which says
/// nothing of what it returns.
fn is_spelled_in(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    match mir.types.get(ty) {
        Some(Type::TypeParam { name: found }) => *found == name,
        Some(Type::Function(function))
            if !function.may_throw
                && crate::emitter::is_erased_unknown_rest_function_in(&mir.types, function) =>
        {
            false
        }
        Some(kind) => kind.children().any(|child| is_spelled_in(mir, child, name)),
        None => false,
    }
}

/// The type parameters of `function` that every call has to name
/// (`take::<f64>(2.0)`), since rustc cannot infer them from its arguments
/// ([`is_inferable`]).
///
/// A call names what the source's checker resolved there
/// (`smelt_hir::TypeArguments`), or its destination holds. One that knows
/// neither names the erased value, for itself alone: a caller that does not
/// know the type takes nothing from the callers that do.
pub(crate) fn named_type_params(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    elision: &TypeParamElision,
) -> Vec<Symbol> {
    function
        .type_params
        .iter()
        .map(|type_param| type_param.name)
        .filter(|name| {
            is_named_by_calls(mir, function, owned, *name)
                && !is_inferable(mir, function, owned, elision, *name)
        })
        .collect()
}

/// The type parameters of the free function or static method `function` that only its return
/// type spells: no parameter mentions them, and the return does
/// (`take(n: number): <T>(items: T[]) => T[]`, whose `T` the frontend hoists
/// from the returned signature, or `empty<T>(): T[]`).
///
/// The call's destination holds the instance the checker resolved (the frontend
/// binds it from the call's type), so a call that states no argument for one is
/// bound from there ([`return_only_bindings`]).
pub(crate) fn return_only_type_params(mir: &Mir, function: &MirFunction) -> Vec<Symbol> {
    let receiver_free = matches!(
        function.origin,
        smelt_mir::HirOrigin::Body(_) | smelt_mir::HirOrigin::ClassStaticMethod { .. }
    );
    if !receiver_free || function.rest.is_some() {
        return Vec::new();
    }
    function
        .type_params
        .iter()
        .map(|type_param| type_param.name)
        .filter(|name| {
            generic_bindings::type_param_occurs(mir, function.return_ty, *name)
                && !function.params.iter().any(|param| {
                    function
                        .locals
                        .get(
                            id_index(param.0, "local index does not fit usize")
                                .unwrap_or(usize::MAX),
                        )
                        .is_none_or(|local| {
                            generic_bindings::type_param_occurs(mir, local.ty, *name)
                        })
                })
        })
        .collect()
}

/// The bindings of `names`, return-only type parameters of `function`
/// ([`return_only_type_params`]), at a call whose destination is `dest_ty`:
/// the callee's return matched against it. A type parameter in
/// `caller_generics`, the ones the calling body spells in Rust, binds as any
/// other type.
pub(crate) fn return_only_bindings(
    mir: &Mir,
    function: &MirFunction,
    names: &[Symbol],
    dest_ty: TypeId,
    caller_generics: &HashSet<Symbol>,
) -> generic_bindings::CalleeTypeParamBindings {
    generic_bindings::collect_bindings_from_types_in_scope(
        mir,
        names,
        &[function.return_ty],
        &[Some(dest_ty)],
        caller_generics,
        &|_| false,
    )
}

/// The type parameters of the class whose `impl<T>` holds `function`, an
/// instance method or a constructor. That `impl` declares them whatever the
/// method does with them, so its body can always spell them. A method copied
/// from a base spells the base's, which the copy's class gives arguments.
fn impl_type_params(mir: &Mir, function: &MirFunction) -> HashSet<Symbol> {
    let (smelt_mir::HirOrigin::ClassMethod { class, .. }
    | smelt_mir::HirOrigin::ClassConstructor { class, .. }) = function.origin
    else {
        return HashSet::new();
    };
    let wrote = crate::classes::inherited_member_declaring_class(mir, function, class);
    crate::classes::find_class(mir, wrote.unwrap_or(class))
        .map_or_default(|found| found.type_params.iter().map(|param| param.name).collect())
}

/// The refusal of a type parameter that some call gives an erased argument.
pub(crate) const ERASED_ARGUMENT: &str =
    "a call site passes an erased argument at a type-parameter position";

/// Why the type parameter `name` of `function` does not lift to a Rust
/// generic: the first check of [`signature_type_params`] it fails, as a stable
/// label for the `erased-generic` record's detail (the demotion-reason
/// report). `None` when the gate itself lifts it, so a use in the body decided
/// ([`crate::type_param_uses`]). Mirrors [`signature_type_params`] check for check; it never
/// decides anything, so a drift between the two mislabels a record but cannot
/// change emitted code.
pub(crate) fn type_param_refusal(
    mir: &Mir,
    function: &MirFunction,
    owned_callback_params: &HashSet<(FuncId, LocalId)>,
    bounds: &BoundTraitPlan,
    elision: &TypeParamElision,
    facts: &LiftingFacts,
    name: Symbol,
) -> Option<&'static str> {
    if !may_declare_own_generics(mir, function) {
        return Some("a virtual slot or constructor cannot declare generics");
    }
    let type_param = function
        .type_params
        .iter()
        .find(|param| param.name == name)?;
    if called_with_erased_type_param_argument_memoized(mir, function, facts) {
        return Some(ERASED_ARGUMENT);
    }
    if !callback_only_params_are_pinned_at_every_call_site(
        mir,
        function,
        owned_callback_params,
        elision,
    ) {
        return Some("a callback-only type parameter is unpinned at a call site");
    }
    if !constraint_admits_lift(mir, function, type_param, bounds) {
        return Some("bounded parameter without a liftable bound trait");
    }
    if !is_inferable(mir, function, owned_callback_params, elision, name)
        && !is_named_by_calls(mir, function, owned_callback_params, name)
    {
        if holds_a_union_of(mir, function, name) {
            return Some(crate::type_param_uses::UseReason::CopiedIntoArgument.label());
        }
        return Some("no inference source in the emitted signature");
    }
    if !callback_occurrences_are_liftable(mir, function, owned_callback_params, name) {
        return Some("a callback position the renderer cannot express");
    }
    None
}

/// Whether `name` is used as a map key anywhere in this function's locals.
///
/// A `SmeltJsMap`/`SmeltRecord` key is compared through the erased JavaScript
/// key-equality projection, which needs `SmeltJsKeyEq` — a trait a bare `T` does
/// not carry, and which generated unions do not implement. The generic bounds
/// cannot support it, and `classes::map_key_bounds` applies the same rule to a class's
/// fields; free functions had no equivalent, which is how es-toolkit's `keyBy`
/// lifted a key-position parameter and failed at its call sites with
/// "the trait bound `SmeltUnion480: SmeltJsKeyEq` is not satisfied".
///
/// Emitting the bound instead of refusing the lift would not help: the error is
/// at the *instantiation*, where the concrete type genuinely lacks the impl.
pub(crate) fn type_param_used_as_map_key(mir: &Mir, function: &MirFunction, name: Symbol) -> bool {
    function
        .locals
        .iter()
        .any(|local| crate::map_key_params::type_param_in_dict_key(mir, local.ty, name))
}

/// Return whether every type parameter that is reachable *only* through a
/// callback is pinned at every static call site of `function`.
///
/// The safety valve, and deliberately narrower than demoting whenever any
/// argument leaves any callee parameter unbound or bound to an erased type:
/// spec files hoist their arguments into `_smelt_tmp_N` locals typed
/// `List<Unknown>`, so that wider rule lets one such call site demote a
/// definition crate-wide.
///
/// This valve avoids that collapse three independent ways:
///
/// * **Scope.** It returns `true` immediately when the function has no
///   callback-only type parameter, which is the case for every definition
///   Increments 1 and 2 lift (each pins its `T` from a value parameter). It
///   therefore cannot move a byte of their output.
/// * **Predicate.** It does *not* require `Concrete`. `Erased` and
///   `Unsupported(..)` are accepted: an erased callback argument still renders
///   a definite adapter whose return spells `SmeltUnknown`, which pins the
///   parameter perfectly well. Demanding `Concrete` is exactly what collapsed
///   the §4.3 version.
/// * **Breadth.** It examines one argument position per callback-only
///   parameter, not an existential over every argument of every call site.
///
/// What is left are the structural holes where *nothing* can pin the parameter,
/// which §1.3 describes and which no textual annotation can repair:
///
/// a. the callback argument is **omitted**, so the trailing-default loop
///    renders `borrowed_default_function_expr` and no closure carries the type;
/// b. the argument's static type is **invisible** to the shared analysis
///    (`operand_type` returns `Err`), so which renderer runs cannot be
///    predicted;
/// c. two arguments demand **incompatible** instantiations of a parameter that
///    has no other pinning source (`Conflict`).
fn callback_only_params_are_pinned_at_every_call_site(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    elision: &TypeParamElision,
) -> bool {
    let param_types: Vec<TypeId> = function
        .params
        .iter()
        .filter_map(|param| {
            function
                .locals
                .get(id_index(param.0, "local index does not fit usize").ok()?)
                .map(|local| local.ty)
        })
        .collect();
    // Only parameters with no direct value position at all are at risk; the
    // rest are pinned by an ordinary argument and need no inference power from
    // the callback position (§1.3).
    let argument_lists = own_argument_lists(mir, function);
    let callback_only: Vec<(Symbol, usize)> = function
        .type_params
        .iter()
        .filter(|type_param| {
            !param_types.iter().any(|&param_ty| {
                type_param_preserved_in_emitted_type(mir, elision, param_ty, type_param.name)
            })
        })
        .filter_map(|type_param| {
            callback_position_of(
                mir,
                function,
                owned,
                elision,
                type_param.name,
                CallbackShapes::Borrowed,
            )
            .map(|index| (type_param.name, index))
        })
        .collect();
    if callback_only.is_empty() && argument_lists.is_empty() {
        return true;
    }

    for caller in &mir.functions {
        for block in &caller.blocks {
            let Some(Terminator::Call {
                callee: smelt_mir::Callee::Static(target, _),
                args,
                ..
            }) = &block.terminator
            else {
                continue;
            };
            if *target != function.id {
                continue;
            }
            let bindings = generic_bindings::collect_bindings(mir, function, caller, args);
            for &(name, index) in &callback_only {
                // (a) the callback argument is omitted entirely.
                let Some(arg) = args.get(index) else {
                    return false;
                };
                // (b) the argument's static type is not resolvable.
                if generic_bindings::operand_type(mir, caller, arg).is_err() {
                    return false;
                }
                // (c) irreconcilable evidence for a parameter with no fallback.
                if matches!(
                    bindings.get(name),
                    Some(generic_bindings::TypeParamBinding::Conflict { .. })
                ) {
                    return false;
                }
            }
            // (d) an argument list (Rule A of
            // `docs/design/variadic-callable-generics.md`) instantiated at
            // anything but a tuple. An erased instantiation renders the list
            // as ONE `SmeltUnknown`, which reads as a single argument: the
            // callback behind it would be called with its first argument only.
            // Unlike an ordinary parameter, it has no sound erased reading, so
            // the list stays the erased rest list instead
            // (`argument_lists::settle_argument_lists`).
            for &name in &argument_lists {
                if !matches!(
                    bindings.get(name),
                    Some(generic_bindings::TypeParamBinding::Concrete(_))
                ) {
                    return false;
                }
            }
        }
    }
    true
}

/// The type parameters of `function` that are argument lists: each types the
/// rest slot of a function type in a parameter or the return of `function`.
fn own_argument_lists(mir: &Mir, function: &MirFunction) -> Vec<Symbol> {
    let mut lists = HashSet::new();
    let mut visit = |ty: TypeId| collect_rest_slot_params(mir, ty, &mut lists);
    for param in &function.params {
        if let Some(local) = id_index(param.0, "local index does not fit usize")
            .ok()
            .and_then(|index| function.locals.get(index))
        {
            visit(local.ty);
        }
    }
    visit(function.return_ty);
    function
        .type_params
        .iter()
        .map(|param| param.name)
        .filter(|name| lists.contains(name))
        .collect()
}

/// Collect every type parameter typing the rest slot of a function type
/// anywhere inside `ty`.
fn collect_rest_slot_params(mir: &Mir, ty: TypeId, lists: &mut HashSet<Symbol>) {
    let Some(kind) = mir.types.get(ty) else {
        return;
    };
    if let Type::Function(function) = kind
        && let Some((_, name)) = generic_bindings::argument_list_slot(mir, function)
    {
        lists.insert(name);
    }
    for child in kind.children() {
        collect_rest_slot_params(mir, child, lists);
    }
}

/// Whether `type_param`'s constraint leaves it free to lift: one naming no
/// member ([`crate::bound_traits::constraint_names_no_member`]: none, an open
/// `object` bound, or a key space carried by the runtime's `SmeltToPropKey`),
/// or a class, interface or `Date` bound whose trait every use and call site
/// goes through ([`bounded_type_param_liftable`]).
///
/// A key bound needs no call-site check: every type it admits renders as a
/// Rust type implementing `SmeltToPropKey`, the erased carrier included, so
/// whatever a caller binds satisfies the emitted bound. Its body uses are
/// judged like an unconstrained parameter's: a value of it is moved, or
/// converted to a property key (`out[k] = v`), never inspected.
fn constraint_admits_lift(
    mir: &Mir,
    function: &MirFunction,
    type_param: &smelt_hir::TypeParamDef,
    bounds: &BoundTraitPlan,
) -> bool {
    crate::bound_traits::constraint_names_no_member(mir, type_param.constraint)
        || bounded_type_param_liftable(mir, function, type_param, bounds)
}

/// Whether the class- or interface-bounded type parameter `type_param` of
/// `function` can be a real Rust generic carrying its bound's trait
/// (`A: AnimalLike`).
///
/// Every condition is structural, and each one guards a way the lifted
/// signature would fail to compile or change behaviour:
///
/// 1. the bound has a planned trait ([`BoundTraitPlan`]), and every member read
///    through this parameter is one of its members;
/// 2. the parameter occurs in value parameters only bare (`a: A`), so each call
///    site's argument type IS the instantiation (`A[]` or a callback would
///    need the trait on a type inferred through a container);
/// 3. no place projects a field or index off a value of the parameter's type,
///    except a write `a.legs = 1` of a field the trait writes (a raw place read
///    would render the erased member lookup against a generic `A`);
/// 4. every static call — from a function or a closure — passes, in each bare
///    position, a type that implements the trait, the function's own `A`
///    (recursion), or a type parameter of the calling free function bounded
///    by the same bound. That last case lifts only if the caller's parameter
///    lifts too, which `EmitContext::decide_generics` enforces
///    crate-wide (see [`bound_forwarding_callers`]).
///
/// Anything else keeps the erased fallback, so `D extends Date` (no class
/// item, no trait) erases exactly as before.
fn bounded_type_param_liftable(
    mir: &Mir,
    function: &MirFunction,
    type_param: &smelt_hir::TypeParamDef,
    bounds: &BoundTraitPlan,
) -> bool {
    let Some(bound) = crate::bound_traits::constraint_bound(mir, type_param.constraint) else {
        return false;
    };
    // `D extends Date` goes through the prelude's `DateLike`, which only
    // `SmeltDate` implements; a class or interface bound needs its planned trait.
    let date_bound = crate::bound_traits::constraint_is_date(mir, type_param.constraint);
    let planned = bounds.trait_for(bound);
    if planned.is_none() && !date_bound {
        return false;
    }
    let implemented_by = |ty: TypeId| match planned {
        Some(trait_plan) => trait_plan.implemented_by(mir, ty),
        None => {
            matches!(mir.types.get(ty), Some(Type::Class { name, args }) if *name == bound && args.is_empty())
        }
    };
    let name = type_param.name;
    // Every parameter `T` occurs in, with its type: bare (`a: A`) or inside a
    // container the call site's argument binds it through (`xs: T[]`,
    // `pair: [T, string]`, `byId: Record<string, T>`). A position the binding
    // cannot read (a callback's parameter, a class argument) keeps `T` erased.
    let mut bound_positions = Vec::new();
    for (index, param) in function.params.iter().enumerate() {
        let Some(ty) = id_index(param.0, "local index does not fit usize")
            .ok()
            .and_then(|slot| function.locals.get(slot))
            .map(|local| local.ty)
        else {
            return false;
        };
        if !generic_bindings::type_param_occurs(mir, ty, name) {
            continue;
        }
        if !binds_through_containers(mir, ty, name) {
            return false;
        }
        bound_positions.push((index, ty));
    }
    if bound_positions.is_empty() {
        return false;
    }
    let mut seen = HashSet::new();
    if !body_uses_bound_only_through_trait(
        mir,
        &function.locals,
        &function.blocks,
        &BoundUse {
            name,
            bound,
            planned,
        },
        &mut seen,
    ) {
        return false;
    }

    let callers = mir
        .functions
        .iter()
        .map(|caller| {
            (
                Some(caller),
                caller.locals.as_slice(),
                caller.blocks.as_slice(),
            )
        })
        .chain(
            mir.closures
                .iter()
                .map(|closure| (None, closure.locals.as_slice(), closure.blocks.as_slice())),
        );
    for (caller, locals, blocks) in callers {
        for block in blocks {
            let Some(Terminator::Call {
                callee: smelt_mir::Callee::Static(target, _),
                args,
                ..
            }) = &block.terminator
            else {
                continue;
            };
            if *target != function.id {
                continue;
            }
            for &(position, param_ty) in &bound_positions {
                let Some(Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) =
                    args.get(position)
                else {
                    return false;
                };
                let Some(arg_ty) = id_index(local.0, "local index does not fit usize")
                    .ok()
                    .and_then(|index| locals.get(index))
                    .map(|decl| decl.ty)
                else {
                    return false;
                };
                let mut bindings = Vec::new();
                if !bind_type_param(mir, param_ty, arg_ty, name, &mut bindings) {
                    return false;
                }
                for bound_ty in bindings {
                    if implemented_by(bound_ty) {
                        continue;
                    }
                    let Some(Type::TypeParam { name: arg_param }) = mir.types.get(bound_ty) else {
                        return false;
                    };
                    let forwarded_by_caller = caller.is_some_and(|calling| {
                        (calling.id == function.id && *arg_param == name)
                            || (matches!(calling.origin, smelt_mir::HirOrigin::Body(_))
                                && calling.type_params.iter().any(|declared| {
                                    declared.name == *arg_param
                                        && crate::bound_traits::constraint_bound(
                                            mir,
                                            declared.constraint,
                                        ) == Some(bound)
                                }))
                    });
                    if !forwarded_by_caller {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Whether every occurrence of type parameter `name` in `ty` sits where a call
/// site's argument type binds it structurally: `ty` is `name` itself, or a
/// list, set, optional, tuple, dict (in its value) or function built from such
/// positions. See [`bind_type_param`].
fn binds_through_containers(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    if !generic_bindings::type_param_occurs(mir, ty, name) {
        return true;
    }
    match mir.types.get(ty) {
        Some(Type::TypeParam { name: found }) => *found == name,
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => {
            binds_through_containers(mir, *item, name)
        }
        Some(Type::Tuple(items) | Type::Class { args: items, .. }) => items
            .iter()
            .all(|item| binds_through_containers(mir, *item, name)),
        Some(Type::Dict(key, value)) => {
            !generic_bindings::type_param_occurs(mir, *key, name)
                && binds_through_containers(mir, *value, name)
        }
        Some(Type::Function(function)) => std::iter::once(&function.return_ty)
            .chain(&function.params)
            .all(|part| binds_through_containers(mir, *part, name)),
        _ => false,
    }
}

/// The types an argument of type `arg` binds type parameter `name` to, read
/// by matching it against the parameter type `param` arm by arm (a `User[]`
/// argument at `xs: T[]` binds `T` to `User`). `false` when the shapes do not
/// line up, so the binding cannot be read and `T` stays erased.
fn bind_type_param(
    mir: &Mir,
    param: TypeId,
    arg: TypeId,
    name: Symbol,
    bindings: &mut Vec<TypeId>,
) -> bool {
    if !generic_bindings::type_param_occurs(mir, param, name) {
        return true;
    }
    match (mir.types.get(param), mir.types.get(arg)) {
        (Some(Type::TypeParam { name: found }), _) if *found == name => {
            bindings.push(arg);
            true
        }
        (Some(Type::List(param_item)), Some(Type::List(arg_item)))
        | (Some(Type::Set(param_item)), Some(Type::Set(arg_item)))
        | (Some(Type::Optional(param_item, _)), Some(Type::Optional(arg_item, _))) => {
            bind_type_param(mir, *param_item, *arg_item, name, bindings)
        }
        // A present value handed to an optional parameter binds its inner type.
        (Some(Type::Optional(param_item, _)), Some(_)) => {
            bind_type_param(mir, *param_item, arg, name, bindings)
        }
        (Some(Type::Tuple(param_items)), Some(Type::Tuple(arg_items)))
            if param_items.len() == arg_items.len() =>
        {
            param_items
                .iter()
                .zip(arg_items)
                .all(|(param_item, arg_item)| {
                    bind_type_param(mir, *param_item, *arg_item, name, bindings)
                })
        }
        (
            Some(Type::Class {
                name: wanted,
                args: param_args,
            }),
            Some(Type::Class {
                name: given,
                args: given_args,
            }),
        ) if wanted == given && param_args.len() == given_args.len() => param_args
            .iter()
            .zip(given_args)
            .all(|(param_arg, given_arg)| {
                bind_type_param(mir, *param_arg, *given_arg, name, bindings)
            }),
        (Some(Type::Dict(_, param_value)), Some(Type::Dict(_, arg_value))) => {
            bind_type_param(mir, *param_value, *arg_value, name, bindings)
        }
        // A function is of one Rust type, so everywhere in it `T` is one type.
        (Some(Type::Function(wanted)), Some(Type::Function(given)))
            if wanted.params.len() == given.params.len() =>
        {
            let mut found = Vec::new();
            let binds = std::iter::once((&wanted.return_ty, &given.return_ty))
                .chain(wanted.params.iter().zip(&given.params))
                .all(|(part, given_part)| {
                    bind_type_param(mir, *part, *given_part, name, &mut found)
                });
            let is_one = found.windows(2).all(|pair| pair.first() == pair.last());
            bindings.extend(found);
            binds && is_one
        }
        _ => false,
    }
}

/// One bounded type parameter and its planned trait, for
/// [`body_uses_bound_only_through_trait`].
struct BoundUse<'plan> {
    /// The type parameter's name.
    name: Symbol,
    /// Its class or interface bound.
    bound: Symbol,
    /// The bound's planned trait; `None` for `Date`, whose `DateLike` carries
    /// no bound members (the frontend dispatches a `D extends Date` receiver
    /// as a `Date`).
    planned: Option<&'plan crate::bound_traits::BoundTrait>,
}

/// Whether one body (and every closure it creates) touches values of the type
/// parameter only through the bound's trait: each `BoundMethod` / `BoundField`
/// on such a receiver names a member of the planned trait, and no place
/// projects a field or index off a local of that type.
fn body_uses_bound_only_through_trait(
    mir: &Mir,
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    bound_use: &BoundUse<'_>,
    seen: &mut HashSet<u32>,
) -> bool {
    let local_is_param = |local: LocalId| {
        id_index(local.0, "local index does not fit usize")
            .ok()
            .and_then(|index| locals.get(index))
            .is_some_and(|decl| {
                matches!(
                    mir.types.get(decl.ty),
                    Some(Type::TypeParam { name: found }) if *found == bound_use.name
                )
            })
    };
    let projects = |place: &Place| match place {
        Place::Field { base, .. } | Place::Index { base, .. } => local_is_param(*base),
        Place::Local(_) | Place::Global { .. } => false,
    };
    let operand_projects = |operand: &Operand| match operand {
        Operand::Copy(place) | Operand::Move(place) => projects(place),
        Operand::Const(_) => false,
    };
    let operand_is_param = |operand: &Operand| match operand {
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            local_is_param(*local)
        }
        Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => false,
    };
    for block in blocks {
        for statement in &block.statements {
            let value = match statement {
                Statement::Assign { value, .. } => value,
                Statement::AssignPlace { place, value } => {
                    let is_stored = matches!(place, Place::Field { field, .. }
                        if bound_use.planned.is_some_and(|planned| planned.store(*field).is_some()));
                    if projects(place) && !is_stored {
                        return false;
                    }
                    value
                }
                Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => continue,
            };
            if let Rvalue::Closure { id, .. } = value
                && seen.insert(id.0)
                && let Some(closure) = mir.closures.iter().find(|candidate| candidate.id == *id)
                && !body_uses_bound_only_through_trait(
                    mir,
                    &closure.locals,
                    &closure.blocks,
                    bound_use,
                    seen,
                )
            {
                return false;
            }
            let mut projected = false;
            value.reads(|operand| {
                if operand_projects(operand) {
                    projected = true;
                }
            });
            if projected {
                return false;
            }
        }
        // In a `try` such a call ends its block.
        for value in block.values() {
            if let Rvalue::BoundMethod {
                receiver,
                bound,
                method: member,
                ..
            }
            | Rvalue::BoundField {
                receiver,
                bound,
                field: member,
            } = value
                && operand_is_param(receiver)
                && (*bound != bound_use.bound
                    || bound_use
                        .planned
                        .is_none_or(|planned| planned.member(*member).is_none()))
            {
                return false;
            }
            if let Rvalue::BoundValue { value: held, .. } = value
                && operand_is_param(held)
                && bound_use
                    .planned
                    .is_none_or(|planned| planned.upcast().is_none())
            {
                return false;
            }
        }
        if let Some(terminator) = &block.terminator {
            // Every operand a terminator reads (call arguments, an op's or an
            // indirect callee's operands, a branch probe, an awaited, returned
            // or thrown value) is a read the trait cannot stand in for.
            let mut projected = false;
            terminator.reads(|operand| projected |= operand_projects(operand));
            if projected {
                return false;
            }
        }
    }
    true
}

/// The call sites that forward a calling free function's own type parameter
/// into a bare bounded position of `function`: `(parameter, caller, caller's
/// parameter)`.
///
/// [`bounded_type_param_liftable`] accepts such an argument when the caller's
/// parameter has the same bound, but the lifted signature is only callable
/// with it while the CALLER's parameter is itself a real generic carrying the
/// same trait. Whether it is depends on what the caller
/// decides, so `EmitContext::decide_generics` erases the parameter whenever a
/// caller listed here erases its own.
pub(crate) fn bound_forwarding_callers(
    mir: &Mir,
    function: &MirFunction,
) -> Vec<(Symbol, FuncId, Symbol)> {
    let bounded = crate::bound_traits::declared_bounds(mir, &function.type_params);
    if bounded.is_empty() {
        return Vec::new();
    }
    let bare_positions: Vec<(usize, Symbol)> = function
        .params
        .iter()
        .enumerate()
        .filter_map(|(index, param)| {
            let ty = function
                .locals
                .get(id_index(param.0, "local index does not fit usize").ok()?)?
                .ty;
            match mir.types.get(ty) {
                Some(Type::TypeParam { name }) if bounded.contains_key(name) => {
                    Some((index, *name))
                }
                _ => None,
            }
        })
        .collect();
    let mut found = Vec::new();
    for caller in mir.static_callers(function.id) {
        if caller.id == function.id {
            continue;
        }
        for block in &caller.blocks {
            let Some(Terminator::Call {
                callee: smelt_mir::Callee::Static(target, _),
                args,
                ..
            }) = &block.terminator
            else {
                continue;
            };
            if *target != function.id {
                continue;
            }
            for &(position, param) in &bare_positions {
                if let Some(arg) = args.get(position)
                    && let Ok(arg_ty) = generic_bindings::operand_type(mir, caller, arg)
                    && let Some(Type::TypeParam { name }) = mir.types.get(arg_ty)
                    && caller
                        .type_params
                        .iter()
                        .any(|declared| declared.name == *name)
                {
                    found.push((param, caller.id, *name));
                }
            }
        }
    }
    found
}

/// Return whether any call site in the crate passes an *erased* argument into a
/// position typed as one of `function`'s own type parameters.
///
/// Rust must be able to infer a unique concrete type argument at every call
/// site. When a generic free function is invoked with an argument whose static
/// type is already erased — `SmeltUnknown`, a union (also emitted as
/// `SmeltUnknown`), or a type parameter from a *different* scope — the emitted
/// argument does not pin the callee's type parameter, so monomorphization fails
/// with `E0283` ("type annotations needed"). Such a function cannot safely emit
/// real generics; it must fall back to the fully erased signature so its
/// parameter accepts the erased value directly.
///
/// This scans every function's `Call` terminators for calls that resolve to
/// `function` and checks the argument at each of its type-parameter positions.
fn called_with_erased_type_param_argument_memoized(
    mir: &Mir,
    function: &MirFunction,
    facts: &LiftingFacts,
) -> bool {
    let known = facts.erased_arguments.borrow().get(&function.id).copied();
    known.unwrap_or_else(|| {
        let answer = called_with_erased_type_param_argument(mir, function);
        facts
            .erased_arguments
            .borrow_mut()
            .insert(function.id, answer);
        answer
    })
}

/// Whether some call passes an erased value at a bare type-parameter position.
fn called_with_erased_type_param_argument(mir: &Mir, function: &MirFunction) -> bool {
    // Parameter positions whose declared type is exactly one of the function's
    // own type parameters (`x: T`). Nested shapes (`T[]`) still bind `T` from
    // the argument's element type, so only bare-parameter positions are checked.
    let own_params: HashSet<Symbol> = function
        .type_params
        .iter()
        .map(|param| param.name)
        .collect();
    // An implicit parameter (`x: any`, `docs/design/any-as-generic.md`) bound
    // to the erased carrier at a call site is what the source said: that
    // caller passes an `any`, and Rust infers `SmeltUnknown` for it. It never
    // demotes the function.
    let implicit: HashSet<Symbol> = function
        .type_params
        .iter()
        .filter(|param| param.implicit_param.is_some())
        .map(|param| param.name)
        .collect();
    // Unbounded parameters: the erased carrier itself (`SmeltUnknown`)
    // satisfies every bound such a `T` carries, so an argument of exactly that
    // type instantiates it (`T = SmeltUnknown`) at its call site.
    let unbounded: HashSet<Symbol> = function
        .type_params
        .iter()
        .filter(|param| param.constraint.is_none())
        .map(|param| param.name)
        .collect();
    let explicit: Vec<Symbol> = function
        .type_params
        .iter()
        .map(|param| param.name)
        .filter(|name| !implicit.contains(name))
        .collect();
    let mut bare_type_param_positions: Vec<usize> = Vec::new();
    // The type of each position, less its absence.
    let mut declared: Vec<(usize, TypeId)> = Vec::new();
    let mut unbounded_positions: HashSet<usize> = HashSet::new();
    for (index, param) in function.params.iter().enumerate() {
        let Some(local) = id_index(param.0, "local index does not fit usize")
            .ok()
            .and_then(|local| function.locals.get(local))
        else {
            continue;
        };
        let (payload, ..) = smelt_hir::type_normalize::peel_optional(&mir.types, local.ty);
        if function.rest.is_none_or(|rest| rest != index) {
            declared.push((index, payload));
        }
        if let Some(Type::TypeParam { name }) = mir.types.get(local.ty)
            && own_params.contains(name)
            && !implicit.contains(name)
        {
            bare_type_param_positions.push(index);
            if unbounded.contains(name) {
                unbounded_positions.insert(index);
            }
        }
    }
    if explicit.is_empty() {
        return false;
    }
    if closure_passes_a_bare_function(mir, function, &explicit, &declared) {
        return true;
    }

    for caller in mir.static_callers(function.id) {
        for block in &caller.blocks {
            let Some(Terminator::Call {
                callee: smelt_mir::Callee::Static(target, _),
                args,
                ..
            }) = &block.terminator
            else {
                continue;
            };
            if *target != function.id {
                continue;
            }
            // A function value (`same(callback)`) is an `Rc<dyn Fn(..)>`,
            // which has none of the traits a lifted parameter is bounded
            // by (`Default`, `IntoSmeltUnknown`, `SmeltFromUnknown`), and
            // a list or a map of functions has them only when its elements
            // do: no `T` exists for it, so it crosses as the erased carrier.
            let binds_function = binds_a_bare_function(mir, &explicit, &declared, args, &|arg| {
                generic_bindings::operand_type(mir, caller, arg).ok()
            });
            if binds_function {
                return true;
            }
            for &position in &bare_type_param_positions {
                let Some(arg) = args.get(position) else {
                    continue;
                };
                // A RECURSIVE call passing the function's own `T` (`mk(x)`
                // inside `mk<T>(x: T)`) pins `T` to itself: the parameter is
                // from this scope, not another one, so Rust infers it.
                if caller.id == function.id
                    && generic_bindings::operand_type(mir, caller, arg).is_ok_and(|ty| {
                        matches!(
                            mir.types.get(ty),
                            Some(Type::TypeParam { name }) if own_params.contains(name)
                        )
                    })
                {
                    continue;
                }
                // A calling free function forwarding its OWN type parameter,
                // bounded by the same class or interface as this position's,
                // pins the parameter as long as the caller's parameter is a
                // real generic too — which `decide_generics`
                // enforces through `bound_forwarding_callers`.
                if forwards_same_bound(mir, function, position, caller, arg) {
                    continue;
                }
                // An `any`/`unknown` argument (a JSON value, an untyped
                // source) at an unbounded `x: T` is emitted as the carrier
                // itself, a concrete Rust type: it pins `T = SmeltUnknown` at
                // this call, where the value really is erased, and leaves the
                // definition generic for every typed caller. The caller's own
                // type parameter pins it the same way whichever way the
                // caller renders: a lifted `U` is the Rust type `U`, an erased
                // one is the carrier. One the caller does not declare (an
                // argument lowered against the callee's own `T`), a union
                // stored erased or a projection still demotes: its emitted
                // argument does not name one type rustc can infer.
                if unbounded_positions.contains(&position)
                    && !matches!(arg, Operand::Const(_))
                    && generic_bindings::operand_type(mir, caller, arg).is_ok_and(|ty| {
                        match mir.types.get(ty) {
                            Some(Type::Unknown) => true,
                            Some(Type::TypeParam { name }) => {
                                caller
                                    .type_params
                                    .iter()
                                    .any(|declared| declared.name == *name)
                                    || impl_type_params(mir, caller).contains(name)
                            }
                            _ => false,
                        }
                    })
                {
                    continue;
                }
                if operand_type_is_erased(mir, caller, arg) {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether a call's arguments make one of `params` a type that holds a function
/// value ([`holds_bare_function`]).
///
/// `declared` are the callee's positions, each with its type less its absence.
/// The list of a `T[]` binds `T` as an argument of `T` does.
fn binds_a_bare_function(
    mir: &Mir,
    params: &[Symbol],
    declared: &[(usize, TypeId)],
    args: &[Operand],
    type_of: &dyn Fn(&Operand) -> Option<TypeId>,
) -> bool {
    declared.iter().any(|(position, pattern)| {
        let Some(actual) = args.get(*position).and_then(type_of) else {
            return false;
        };
        let (given, ..) = smelt_hir::type_normalize::peel_optional(&mir.types, actual);
        let bindings =
            generic_bindings::collect_bindings_from_types(mir, params, &[*pattern], &[Some(given)]);
        params.iter().any(|param| match bindings.get(*param) {
            Some(generic_bindings::TypeParamBinding::Concrete(ty)) => holds_bare_function(mir, ty),
            Some(generic_bindings::TypeParamBinding::Conflict { first, second }) => {
                holds_bare_function(mir, first) || holds_bare_function(mir, second)
            }
            Some(
                generic_bindings::TypeParamBinding::Unbound
                | generic_bindings::TypeParamBinding::Erased
                | generic_bindings::TypeParamBinding::Unsupported(_),
            )
            | None => false,
        })
    })
}

/// Whether a call of `function` inside a closure gives one of `params` a value
/// no lifted type parameter can hold ([`binds_a_bare_function`]).
fn closure_passes_a_bare_function(
    mir: &Mir,
    function: &MirFunction,
    params: &[Symbol],
    declared: &[(usize, TypeId)],
) -> bool {
    mir.static_closure_callers(function.id).any(|caller| {
        caller.blocks.iter().any(|block| {
            let Some(Terminator::Call {
                callee: smelt_mir::Callee::Static(target, _),
                args,
                ..
            }) = &block.terminator
            else {
                return false;
            };
            *target == function.id
                && binds_a_bare_function(mir, params, declared, args, &|arg| {
                    generic_bindings::operand_type_in(mir, &caller.locals, function.language, arg)
                        .ok()
                })
        })
    })
}

/// Whether a value of `ty` holds a typed callable (`Rc<dyn Fn(..)>`) outside a
/// type that converts by its own impl (a class, a union enum). A callable has
/// neither `IntoSmeltUnknown` nor `SmeltFromUnknown`: its erasure is the adapter
/// the emitter writes.
pub(crate) fn holds_bare_function(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Function(_)) => true,
        Some(Type::Class { .. } | Type::Union(_)) | None => false,
        Some(other) => other
            .children()
            .any(|child| holds_bare_function(mir, child)),
    }
}

/// Whether argument `arg` of a call from `caller` into position `position` of
/// `function` is the caller's own type parameter bounded by the same class or
/// interface as the callee's bare parameter at that position.
fn forwards_same_bound(
    mir: &Mir,
    function: &MirFunction,
    position: usize,
    caller: &MirFunction,
    arg: &Operand,
) -> bool {
    let declared_bound = function
        .params
        .get(position)
        .and_then(|param| function.locals.get(usize::try_from(param.0).ok()?))
        .and_then(|local| match mir.types.get(local.ty) {
            Some(Type::TypeParam { name }) => function
                .type_params
                .iter()
                .find(|declared| declared.name == *name)
                .and_then(|declared| {
                    crate::bound_traits::constraint_bound(mir, declared.constraint)
                }),
            _ => None,
        });
    let Some(callee_bound) = declared_bound else {
        return false;
    };
    matches!(caller.origin, smelt_mir::HirOrigin::Body(_))
        && generic_bindings::operand_type(mir, caller, arg).is_ok_and(|ty| {
            matches!(mir.types.get(ty), Some(Type::TypeParam { name }) if caller
                .type_params
                .iter()
                .any(|declared| declared.name == *name
                    && crate::bound_traits::constraint_bound(mir, declared.constraint) == Some(callee_bound)))
        })
}

/// Return whether an operand's static type is erased for codegen purposes
/// (`SmeltUnknown`, `Never`, a union emitted as `SmeltUnknown`, or a type
/// parameter that is not resolvable to a concrete type at the call site).
///
/// The place arm and the erasure test are shared with
/// [`crate::generic_bindings`] so this scan and the call-site binding matcher
/// cannot grow different notions of "erased argument". The three-valued binding
/// result collapses onto this boolean as follows:
///
/// | shared result | here | why |
/// | --- | --- | --- |
/// | resolved type | [`generic_bindings::actual_type_is_erased`] | the shared classifier |
/// | `Err(ProjectedOperand)` | erased | a field/index projection carries no type of its own |
/// | `Err(ShapeMismatch)` | erased | the caller local is missing, so nothing pins the parameter |
/// | `Err(MissingLiteralType)` | unreachable | constants short-circuit below |
///
/// The `Operand::Const` arm is deliberately *not* delegated. This scan treats
/// every literal as pinning, while `generic_bindings` resolves a real `TypeId`
/// and therefore classifies a JS symbol literal (`Type::Unknown`) as erased.
/// Widening this arm would demote functions that are generic today, so it stays
/// frozen until the increment that rewrites this predicate's caller.
fn operand_type_is_erased(mir: &Mir, caller: &MirFunction, operand: &Operand) -> bool {
    // Literal constants (numbers, strings, booleans) are concrete and pin
    // the type parameter, so they never force erasure.
    if matches!(operand, Operand::Const(_)) {
        return false;
    }
    match generic_bindings::operand_type(mir, caller, operand) {
        // A union with an arm typed by the caller's own parameter is one Rust
        // type whichever way the caller renders that parameter, as a bare
        // parameter of the caller is.
        Ok(ty) => generic_bindings::actual_type_is_erased(mir, ty, &|union| {
            crate::union_storage::union_is_concrete(mir, union, &|name| {
                caller
                    .type_params
                    .iter()
                    .any(|declared| declared.name == name)
            })
        }),
        // A missing local or a field/index projection is conservatively erased.
        Err(
            generic_bindings::BindingUnsupportedReason::ProjectedOperand
            | generic_bindings::BindingUnsupportedReason::ShapeMismatch,
        ) => true,
        Err(_) => false,
    }
}

/// Return whether `name` survives into the *emitted Rust* rendering of `ty`,
/// in a position Rust can infer a type argument from.
///
/// The question — "does the emitted Rust type still mention this parameter?" —
/// is identical inside and outside a callback, so this one walk is applied at
/// two sites: to a value parameter's own type (the *direct* half of the gate,
/// `T`, `T[]`, `Set<T>`, `Option<T>`, a tuple element, a dict key/value), and
/// by [`type_param_inferable_through_callback`] to each parameter and the
/// return of a callback that will be emitted as an `F{n}: Fn(..) + ?Sized`
/// bound. Writing a second enumeration for the callback half would let the two
/// drift; §4.3 of `estk-callback-generics-plan.md` (in git history) is really
/// guarding against that drift, so the callback half reuses this walk verbatim
/// and inherits its exclusions for free.
///
/// The walk must mirror what codegen actually EMITS for a type
/// (see `FunctionEmitter::rust_type`): it only descends through shapes
/// that preserve the type parameter in the emitted Rust. It intentionally does
/// NOT descend into:
/// - **`Union`** — a union erases to `SmeltUnknown` in emission, so a `T`
///   inside `T | string` disappears from the emitted signature and cannot be
///   inferred (`E0283`). A *concrete* union renders as its generated enum
///   with arguments resolved through the render position's substitution, but
///   inference through an enum argument is not modelled here, so the walk
///   stays conservative and treats the union as opaque;
/// - **`Function`** — a callback boundary. Reached by
///   [`type_param_in_callback`] as an *occurrence* walk, and as an inference
///   source only through [`type_param_inferable_through_callback`], which
///   descends exactly one level. A function type nested *inside* a callback is
///   no inference source: `callback_occurrences_are_liftable` already refuses
///   the shape, and a nested `&dyn Fn` / `Rc<dyn Fn>` argument position is
///   invariant.
///
/// Known over-approximation, shared by both callers: a `Type::Class` whose
/// name does not resolve renders `SmeltUnknown` and drops its arguments, yet
/// this walk descends into them.
///
/// This is deliberately *narrower* than
/// [`generic_bindings::match_types`](crate::generic_bindings), which does bind
/// through `Type::Function` at any depth.
fn type_param_preserved_in_emitted_type(
    mir: &Mir,
    elision: &TypeParamElision,
    ty: TypeId,
    name: Symbol,
) -> bool {
    match mir.types.get(ty) {
        Some(Type::TypeParam { name: param_name }) => *param_name == name,
        // Unions erase to `SmeltUnknown` and functions are a callback boundary,
        // so neither preserves the type parameter in a directly-inferable value
        // position.
        Some(Type::Union(_) | Type::Function(_)) | None => false,
        // A generated class or interface spells only its carried positions
        // (`crate::generic_elision`). `ListOfRecursiveArraysOrValues<T>`, whose
        // `T` reaches no field, emits as the bare struct, so an argument at an
        // elided position gives Rust nothing to infer the parameter from
        // (E0282 at es-toolkit's compat `flattenDeep`, whose only `T` is there).
        Some(Type::Class { name: class, args }) => args.iter().enumerate().any(|(index, arg)| {
            elision.is_carried(*class, index)
                && type_param_preserved_in_emitted_type(mir, elision, *arg, name)
        }),
        Some(other) => other
            .children()
            .any(|child| type_param_preserved_in_emitted_type(mir, elision, child, name)),
    }
}

/// Whether `name` is inferable from a callback's return type `ty`: a value
/// position of it ([`type_param_preserved_in_emitted_type`]), or, when the
/// callback returns a callable (`() => Iterable<T>` returns the thunk
/// `() => Generator<T>`), a value position of that callable's own return.
/// rustc infers it the same way, through the closure's return type: the
/// returned `Rc<dyn Fn() -> R>` names `R` whole.
fn type_param_preserved_in_returned_value(
    mir: &Mir,
    elision: &TypeParamElision,
    ty: TypeId,
    name: Symbol,
) -> bool {
    match mir.types.get(ty) {
        Some(Type::Function(returned)) => {
            type_param_preserved_in_returned_value(mir, elision, returned.return_ty, name)
        }
        _ => type_param_preserved_in_emitted_type(mir, elision, ty, name),
    }
}

/// Return whether `name` appears anywhere inside a function-typed sub-shape of
/// `ty` (a callback parameter or return).
///
/// The walk descends through value wrappers to find a nested `Type::Function`,
/// then checks whether `name` occurs anywhere within that function type using
/// the shared [`generic_bindings::type_param_occurs`] walk.
///
/// The occurrence half of the eligibility rule implemented by
/// [`callback_occurrences_are_liftable`]: it answers "does `name` reach a
/// function-typed sub-shape of `ty` at all", and the caller decides whether the
/// position that occurrence sits in is one the renderer can express.
///
/// [`type_param_inferable_through_callback`] is the narrower question of
/// positions Rust can *infer* from. Here the walk is a *demotion* trigger, so
/// being deliberately wide (it descends unions, tuples, class arguments and
/// generator shapes) is the conservative direction.
pub(crate) fn type_param_in_callback(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    match mir.types.get(ty) {
        Some(function @ Type::Function(_)) => function
            .children()
            .any(|child| generic_bindings::type_param_occurs(mir, child, name)),
        Some(other) => other
            .children()
            .any(|child| type_param_in_callback(mir, child, name)),
        None => false,
    }
}

/// Return the parameter index of the callback that lets Rust infer `name`, if
/// any.
///
/// A type parameter that reaches no direct value parameter can still be
/// inferred when it occupies a position of a callback emitted as `&F{n}` with
/// an `F{n}: Fn(..) + ?Sized` bound: rustc infers the parameter *through* that
/// bound from the closure's own type. A `&dyn Fn(..)` argument position is an
/// unsize coercion, which is far weaker — rustc must know the target type
/// before it can unsize, and `dyn Fn` is invariant in its argument types — so a
/// callback-only parameter cannot be inferred through that representation at
/// all.
///
/// The two rules are therefore coupled, and the coupling is mechanical rather
/// than restated: step 1 below is the *same call*
/// [`callback_generic_params`] makes when it decides which parameters receive
/// an `F{n}` name. So "inferable through a callback" and "emitted as an `F{n}`
/// with an `Fn` bound" are the same set by construction. If they were allowed
/// to disagree, the gate would declare a `T` whose only home in the signature
/// was a `&dyn Fn(T)` argument position — E0283 at every call site.
///
/// An OWNED callback ([`owned_callback_param_is_liftable`]: stored, captured,
/// or held across an `await`, emitted `Rc<dyn Fn(..)>`) is an inference
/// source for a different reason: a call site that pins the callee does not
/// unsize the argument into the declared slot, it adapts it to the slot
/// INSTANTIATED at that site (`StaticArgumentKind::OwnedGenericCallback`,
/// `Rc<dyn Fn(&JsString, f64) -> SmeltFuture<f64>>`), a value of exactly that
/// type, from which rustc reads every parameter. That is what lets
/// `mapAsync<T, R>(xs: T[], f: (x: T) => Promise<R>)` keep `R`, whose only
/// home is the callback's promise. A call site that does not pin it is the
/// valve's question ([`callback_only_params_are_pinned_at_every_call_site`]).
///
/// The index rather than a bool is returned so
/// [`callback_only_params_are_pinned_at_every_call_site`] can scan exactly the
/// one argument position that carries the parameter. One decision flows through
/// the gate, the valve and the representation; there is no place for a second
/// opinion to form.
fn type_param_inferable_through_callback(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    elision: &TypeParamElision,
    name: Symbol,
) -> Option<usize> {
    callback_position_of(
        mir,
        function,
        owned,
        elision,
        name,
        CallbackShapes::BorrowedOrOwned,
    )
}

/// Which callback representations [`callback_position_of`] accepts as an
/// inference source.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CallbackShapes {
    /// Only a borrowed `&F{n}` callback, inferred from the closure's own type.
    Borrowed,
    /// A borrowed callback or an owned `Rc<dyn Fn(..)>` one, adapted to the
    /// slot instantiated at each call site.
    BorrowedOrOwned,
}

/// The index of the first parameter of `function` that is a callback of an
/// accepted representation (`shapes`) with `name` in one of its parameter
/// positions or its return: the body of
/// [`type_param_inferable_through_callback`].
fn callback_position_of(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    elision: &TypeParamElision,
    name: Symbol,
    shapes: CallbackShapes,
) -> Option<usize> {
    for (index, param) in function.params.iter().enumerate() {
        // The shape half of §4.4, asked through the renderer's own predicate.
        // An owned callback (`Rc<dyn Fn(..)>`) qualifies too when `shapes`
        // admits it: see [`type_param_inferable_through_callback`].
        if !callback_param_shape_is_liftable(mir, function, owned, index, *param)
            && (shapes == CallbackShapes::Borrowed
                || !owned_callback_param_is_liftable(mir, function, owned, index, *param))
        {
            continue;
        }
        let local_index = id_index(param.0, "local index does not fit usize").ok()?;
        let local = function.locals.get(local_index)?;
        let Some(Type::Function(callback)) = mir.types.get(local.ty) else {
            continue;
        };
        // An erased-unknown-rest callback (`(...args: T[]) => unknown`) is the
        // shape `rust_type` renders as the concrete struct
        // `SmeltErasedFunction`. The *parameter* declaration of a borrowed one
        // still goes through `param_type`, so the callee would advertise
        // a real `Fn` bound — but every call site hands it a
        // `SmeltErasedFunction` VALUE (`function_shape_adapter` bails out
        // early when both sides are that shape), and that struct implements no
        // `Fn` trait, so there is nothing to infer through and the argument
        // would not even satisfy the bound. This exclusion lives
        // in the *inference* predicate rather than in the shared shape
        // predicate because it is an inference question, not a representation
        // one: `callback_param_shape_is_liftable` also fixes the `F{n}` set.
        if crate::emitter::is_erased_unknown_rest_function_in(&mir.types, callback) {
            continue;
        }
        // A callback *parameter* position, excluding the callback's own packed
        // rest parameter (reshaped by the rest-vector adapter rather than
        // passed positionally, so its declaration does not correspond to the
        // bound's argument slot), or the callback's return position.
        let inferable = callback
            .params
            .iter()
            .enumerate()
            .any(|(nested_index, nested)| {
                callback.rest != Some(nested_index)
                    && type_param_preserved_in_emitted_type(mir, elision, *nested, name)
            })
            || type_param_preserved_in_returned_value(mir, elision, callback.return_ty, name);
        if inferable {
            return Some(index);
        }
    }
    None
}

/// Whether `name` is inferable from an OWNED callback parameter whose rest
/// slot is one of `function`'s own argument lists (`f: (...args: A) => R`,
/// Rule A of `docs/design/variadic-callable-generics.md`).
///
/// Such a slot never matches the caller's positional callable, so every call
/// site bridges the argument (`record_slot_abi::slot_abi_bridge`), and the
/// bridge binds its adapter to the slot type INSTANTIATED at that site
/// (`let smelt_slot_adapted: Rc<dyn Fn((f64,)) -> bool> = ..`). rustc then
/// reads every parameter of the slot, the argument list and the return alike,
/// off a value of exactly that type, with no unsize coercion in between.
fn type_param_inferable_through_argument_list_callback(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    elision: &TypeParamElision,
    name: Symbol,
) -> bool {
    function.params.iter().enumerate().any(|(index, param)| {
        if !owned_callback_param_is_liftable(mir, function, owned, index, *param) {
            return false;
        }
        let Some(local) = id_index(param.0, "local index does not fit usize")
            .ok()
            .and_then(|slot| function.locals.get(slot))
        else {
            return false;
        };
        let Some(Type::Function(callback)) = mir.types.get(local.ty) else {
            return false;
        };
        let Some((_, list)) = generic_bindings::argument_list_slot(mir, callback) else {
            return false;
        };
        function
            .type_params
            .iter()
            .any(|declared| declared.name == list)
            && (list == name
                || callback
                    .params
                    .iter()
                    .chain(std::iter::once(&callback.return_ty))
                    .any(|part| type_param_preserved_in_emitted_type(mir, elision, *part, name)))
    })
}

/// Whether `function` returns a callable in which `name` occurs only at the
/// top level (`(data: T[]) => T[]`, `(value: T) => boolean`, an argument list
/// `(...args: A) => R`): every call site adapts that result to the ABI the
/// caller holds (`call::returned_callable_bridge`), so the occurrence needs no
/// ABI the caller already shares. A callable nested deeper (a curried
/// `(a: T) => (b: T) => ..`, one in a record or a list) has no such adapter.
fn returned_callable_is_bridged(mir: &Mir, function: &MirFunction, name: Symbol) -> bool {
    let Some(Type::Function(returned)) = mir.types.get(function.return_ty) else {
        return false;
    };
    returned
        .params
        .iter()
        .chain(std::iter::once(&returned.return_ty))
        .all(|part| !type_param_in_callback(mir, *part, name))
}

/// Return whether every callback occurrence of `name` in `function`'s parameter
/// list sits in a position the current callback representation can express.
///
/// §4.4 of `estk-callback-generics-plan.md` (in git history) scopes callback-borne
/// generics to a **direct, required, borrowed, non-rest** `Type::Function`
/// parameter. A parameter that mentions `name` inside a function type in any
/// other shape demotes the whole function to erasure, because the callee
/// signature and the call-site argument would be rendered by two different
/// paths that cannot agree:
///
/// * **optional** (`Type::Optional(Function, _)`) — lowers to
///   `Option<Rc<dyn Fn(T) -> _>>`. An omitted argument is `None`, which carries
///   no closure and therefore no `T`; the call site must name a concrete
///   element type for the `None` and picks the erased one (`E0308`, and `E0631`
///   on the synthesized default closure). This is also exactly the shape
///   `emitter::callee_param_is_owned_callback_sink` classifies as an owned sink.
/// * **owned or escaping** is allowed since the async-callback rule: the
///   emitter's ownership fixpoint decided this parameter is stored, returned,
///   captured or awaited across, so it lowers to an owned `Rc<dyn Fn(..)>`;
///   its call sites adapt the argument to the instantiated slot
///   (`StaticArgumentKind::OwnedGenericCallback`, see
///   [`owned_callback_param_is_liftable`]).
/// * **nested inside a container, or inside another function type** — the
///   occurrence is behind a wrapper the adapter renderers do not walk into, so
///   the callee would advertise `T` in a position no call site substitutes.
/// * **rest** (`function.rest == Some(index)`) — a packed rest parameter is
///   emitted as an erased sequence of callables; there is no single declared
///   callback whose type the call site can be substituted against.
///
/// `owned` is the emitter's `compute_owned_callback_params` fixpoint, threaded
/// in by the caller. It is deliberately *the same* set the renderer consults
/// (`FunctionEmitter::compute_owned_callback_params`) so the gate cannot disagree with
/// the representation it is predicting.
///
/// Only parameter positions are examined. A callback in the *return* type is
/// produced by the callee's own body rather than supplied by a call site, so it
/// has no argument to disagree with.
fn callback_occurrences_are_liftable(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    name: Symbol,
) -> bool {
    for (index, param) in function.params.iter().enumerate() {
        let Ok(local_index) = id_index(param.0, "local index does not fit usize") else {
            return false;
        };
        let Some(local) = function.locals.get(local_index) else {
            return false;
        };
        if !type_param_in_callback(mir, local.ty, name) {
            // No callback occurrence in this parameter at all; a direct value
            // position such as `T` or `T[]` is handled by
            // `type_param_preserved_in_emitted_type`.
            continue;
        }
        // A callback that is one arm of a union parameter (`test: ((item: T)
        // => boolean) | T`) is stored as that arm of the generic enum,
        // `SmeltUnionN<T>::Mk(Rc<dyn Fn(&T) -> bool>)`, never as an `&F{n}`
        // bound, and so it is in a list of such unions or an optional one. A
        // call site builds the enum at the type it gives `T`.
        if let Some(Type::Union(arms)) = mir.types.get(held_type(mir, local.ty)) {
            if arms
                .iter()
                .all(|arm| union_arm_callback_is_liftable(mir, *arm, name))
            {
                continue;
            }
            return false;
        }
        // There IS a callback occurrence here, so this parameter must be the one
        // eligible shape. The shape half of the rule lives in
        // `callback_param_shape_is_liftable` so the Increment-2 renderer asks
        // exactly this question and the two cannot grow two notions of it.
        // An owned callback may carry `name`. When the function also RETURNS a
        // callable mentioning it (`keepCallback<T>(.., cb): (v: T) => boolean {
        // return cb; }`), the returned value keeps the declared `Fn(&T)` ABI
        // while the caller's local expects the instantiated `Fn(f64)`, so the
        // call site must be able to adapt it (`returned_callable_is_bridged`).
        let borrowed = callback_param_shape_is_liftable(mir, function, owned, index, *param);
        let owned_liftable = owned_callback_param_is_liftable(mir, function, owned, index, *param)
            && (!type_param_in_callback(mir, function.return_ty, name)
                || returned_callable_is_bridged(mir, function, name));
        if !borrowed && !owned_liftable {
            return false;
        }
        let Some(Type::Function(callback)) = mir.types.get(local.ty) else {
            return false;
        };
        // Direct callback parameter — but the occurrence must be at its own
        // top level, not inside a further nested function type.
        if callback
            .params
            .iter()
            .any(|nested| type_param_in_callback(mir, *nested, name))
            || !returned_callable_is_liftable(mir, callback.return_ty, name)
        {
            return false;
        }
    }
    true
}

/// What a parameter of type `ty` holds one or more of, or nothing: the element
/// of its lists, past any absence.
fn held_type(mir: &Mir, ty: TypeId) -> TypeId {
    match mir.types.get(ty) {
        Some(Type::Optional(inner, _) | Type::List(inner)) => held_type(mir, *inner),
        _ => ty,
    }
}

/// Whether one arm of a union parameter carries `name` in a callback the
/// generic enum can store: no callback at all (a value arm such as `T` or
/// `T[]`), or a function arm that has `name` at its own top level, as a
/// direct callback parameter must (no function type nested in its
/// parameters mentions it, and its result is liftable).
///
/// Behavioral requirement: none, the rule chooses a signature. Type
/// preservation: the arm renders `Rc<dyn Fn(&T, ..) -> R>` in the enum the
/// call site instantiates at the bound `T`, so the argument closure is
/// adapted to exactly that slot, as an owned generic callback is.
fn union_arm_callback_is_liftable(mir: &Mir, arm: TypeId, name: Symbol) -> bool {
    match mir.types.get(arm) {
        Some(Type::Function(callback)) => {
            !callback
                .params
                .iter()
                .any(|nested| type_param_in_callback(mir, *nested, name))
                && returned_callable_is_liftable(mir, callback.return_ty, name)
        }
        _ => !type_param_in_callback(mir, arm, name),
    }
}

/// Whether a callback's return type `ty` carries `name` only where the call
/// site supplies it whole: no function type inside it mentions `name`, or the
/// returned value is itself a callable (`() => Iterable<T>` lowers its result
/// to a thunk `() => Generator<T>`) whose parameters do not mention `name`,
/// recursively, so `name` reaches it only through what it returns.
///
/// Behavioral requirement: none, the rule chooses a signature. Type
/// preservation: the callback's result is produced by the argument and
/// returned through the callee unchanged, so a lifted `T` met there is the
/// argument's own element type; a parameter of the returned callable would be
/// supplied by the callee's body, which renders it under the declared ABI the
/// call-site adapters do not bridge, so it still demotes.
fn returned_callable_is_liftable(mir: &Mir, ty: TypeId, name: Symbol) -> bool {
    match mir.types.get(ty) {
        Some(Type::Function(returned)) => {
            !returned
                .params
                .iter()
                .any(|param| generic_bindings::type_param_occurs(mir, *param, name))
                && returned_callable_is_liftable(mir, returned.return_ty, name)
        }
        _ => !type_param_in_callback(mir, ty, name),
    }
}

/// The *shape* half of §4.4: is parameter `index` a **direct, required,
/// borrowed, non-rest** `Type::Function` parameter?
///
/// Name-independent on purpose. [`callback_occurrences_are_liftable`] asks it
/// about the parameters that mention a given type parameter, and the `&F{n}`
/// renderer ([`callback_generic_params`]) asks it about every parameter;
/// sharing one predicate is what keeps the gate and the representation from
/// growing two different notions of "liftable callback shape".
///
/// * **direct / required** — the local's type must be *exactly* `Type::Function`.
///   `MirFunction` has no separate optionality flag, so an optional parameter is
///   spelled `Type::Optional(Function, _)` and fails this test, which is precisely
///   the "required" half of the rule.
/// * **non-rest** — `function.rest == Some(index)` is the enclosing function's
///   packed rest parameter, which is emitted as an erased sequence of callables.
///   (Note this is the *enclosing* function's rest, not the callback's own: an
///   erased-unknown-rest callback type is still a perfectly liftable parameter.)
/// * **borrowed** — `owned` is the emitter's `compute_owned_callback_params`
///   fixpoint; an owned parameter lowers to `Rc<dyn Fn(..)>`, not to a borrow.
/// * **mentions a type parameter** — the parameter's type must mention a declared
///   type parameter of the function; otherwise there is nothing to carry into the
///   emitted signature.
pub(crate) fn callback_param_shape_is_liftable(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    index: usize,
    param: LocalId,
) -> bool {
    let Ok(local_index) = id_index(param.0, "local index does not fit usize") else {
        return false;
    };
    let Some(local) = function.locals.get(local_index) else {
        return false;
    };
    if !matches!(mir.types.get(local.ty), Some(Type::Function(_))) {
        return false;
    }
    if function.rest == Some(index) {
        return false;
    }
    // The swap exists to carry a type parameter into the `Fn` bound. A callback
    // whose type is already fully concrete (`cb: (v: number) => boolean` inside
    // a generic function) has nothing to carry: it un-erases nothing, it buys a
    // monomorphized copy per call site, and — the reason this is a correctness
    // rule rather than a taste one — `&F0` with `F0: ?Sized` cannot unsize-coerce
    // to a `&dyn Fn(..)` parameter of some other callee, so forwarding it fails
    // with E0277. Such a parameter keeps `&dyn Fn(..)`, exactly as before.
    if !function
        .type_params
        .iter()
        .any(|type_param| generic_bindings::type_param_occurs(mir, local.ty, type_param.name))
    {
        return false;
    }
    !owned.contains(&(function.id, param))
}

/// Whether parameter `index` is an **owned**, direct, required, non-rest
/// `Type::Function` parameter: the second shape a callback occurrence of a
/// type parameter may take.
///
/// An owned callback (stored, returned, captured, or held across an `await`:
/// every callback of an `async fn`, whose future is `'static`) is emitted as
/// `Rc<dyn Fn(&T) -> ..>`, and the lifted `T` already carries `'static`. Its
/// call sites render the argument through
/// `StaticArgumentKind::OwnedGenericCallback`, which adapts it to the slot
/// instantiated at that site and bridges it to the declared ABI, so the
/// substituted signature is met (`firstOf<T>(xs: T[], f: (x: T) =>
/// Promise<boolean>)` emits `first_of<T>(.., f: Rc<dyn Fn(&T) -> ..>)`). A
/// function that also returns a callable mentioning `T` qualifies only where
/// the call site can adapt that result ([`returned_callable_is_bridged`]). The
/// borrowed shape stays [`callback_param_shape_is_liftable`], which alone
/// drives the `&F{n}` rendering.
fn owned_callback_param_is_liftable(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    index: usize,
    param: LocalId,
) -> bool {
    let Ok(local_index) = id_index(param.0, "local index does not fit usize") else {
        return false;
    };
    let Some(local) = function.locals.get(local_index) else {
        return false;
    };
    matches!(mir.types.get(local.ty), Some(Type::Function(_)))
        && function.rest != Some(index)
        && owned.contains(&(function.id, param))
}

/// The generated `F{n}` type-parameter name for each callback parameter of a
/// generic free function, in declaration order.
///
/// A direct required borrowed callback parameter renders as `&F{n}` with an
/// `F{n}: Fn(..) + ?Sized` bound instead of `&dyn Fn(..)`, the monomorphized
/// dispatch a hand-written Rust team would use.
///
/// Scoping: only a function that *already* declares its own `<..>` list gets
/// `F{n}` parameters. This is a structural rule, not a per-function or
/// per-library exception, and it has two reasons. There is nowhere to declare
/// the name otherwise — [`function_impl_generics_list`] is empty for a
/// non-generic function and class members emit no generics suffix at all — and
/// converting an already-concrete `&dyn Fn()` parameter un-erases nothing while
/// buying a monomorphized copy per call site (plan §7, kill criterion 7).
///
/// Naming is deterministic by declaration index and skips any name that
/// collides with a sanitized source type-parameter identifier, so a source
/// `<F0>` pushes the first generated name to `F1`. Generated names appear after
/// the source generics in the emitted list.
pub(crate) fn callback_generic_params(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<(FuncId, LocalId)>,
    lifted: &HashSet<Symbol>,
    plan: &crate::names::RustNames,
) -> Result<Vec<(LocalId, String)>, EmitError> {
    if lifted.is_empty() {
        return Ok(Vec::new());
    }
    let mut taken: HashSet<String> = HashSet::new();
    for type_param in &function.type_params {
        let name = mir
            .symbols
            .get(type_param.name)
            .ok_or_else(|| EmitError::new("function type parameter has unknown symbol"))?;
        taken.insert(crate::names::type_param(name).into_string());
    }
    // Emitted crate types share the generated names' namespace. A source
    // `class F0` lowers to a Rust struct `F0`, and a generated type parameter
    // of the same name shadows it inside the signature, so a `new F0()` in the
    // body resolves against the type parameter instead of the struct. Reserving
    // every emitted class and interface name is the general rule; reserving only
    // source *type-parameter* names was too narrow.
    for decl in crate::names::type_claim_order(mir) {
        taken.insert(plan.type_name(decl.name())?.as_str().to_owned());
    }
    let mut next = 0usize;
    let mut named = Vec::new();
    for (index, param) in function.params.iter().enumerate() {
        if !callback_param_shape_is_liftable(mir, function, owned, index, *param) {
            continue;
        }
        let name = loop {
            let candidate = format!("F{next}");
            next += 1;
            if !taken.contains(&candidate) {
                break candidate;
            }
        };
        named.push((*param, name));
    }
    Ok(named)
}

/// The bounded *source* type parameters of a generic free function, one entry
/// per declared parameter (`T: Clone + Default + IntoSmeltUnknown + ..`).
///
/// Separate so the free-function signature emitter can append the generated
/// `F{n}: Fn(..) + ?Sized` bounds — which need the emitter's substitution-aware
/// type lowering and therefore cannot be rendered here — while keeping source
/// generics first, in declaration order. Empty for a function that stays erased.
pub(crate) fn function_impl_generics_list(
    mir: &Mir,
    function: &MirFunction,
    lifted: &HashSet<Symbol>,
    bounds: &BoundTraitPlan,
    facts: &LiftingFacts,
    type_param_bounds: &str,
    key_bounds: &HashSet<(FuncId, Symbol)>,
) -> Result<Vec<String>, EmitError> {
    if lifted.is_empty() {
        return Ok(Vec::new());
    }
    // Every lifted parameter carries the full bound set. Dropping halves of the
    // erasure round-trip does not work: the emitter inserts conversions in *both*
    // directions at call boundaries, invisibly to any analysis of the MIR body.
    // `flatMap` erases a `U` outbound to call `flatten`, and `pull`/`xor`/
    // `isSubset` un-erase a `T` inbound the same way. Generated records and unions
    // emit `SmeltFromUnknown` (and unions `SmeltJsKeyEq`) so the bounds are
    // satisfiable.
    //
    // Only the lifted parameters get a bound; a constrained sibling erases and
    // must not appear in the emitted generic list.
    function
        .type_params
        .iter()
        .filter(|param| lifted.contains(&param.name))
        .map(|param| {
            // A lifted bounded parameter also carries its bound's generated
            // trait (`A: AnimalLike + ..`); the gate only lifts a
            // constrained parameter whose bound has one.
            let bound_trait = if crate::bound_traits::constraint_is_date(mir, param.constraint) {
                "DateLike + ".to_owned()
            } else if crate::bound_traits::constraint_is_property_key(mir, param.constraint) {
                "SmeltToPropKey + ".to_owned()
            } else {
                crate::bound_traits::constraint_bound(mir, param.constraint)
                    .and_then(|bound| bounds.trait_for(bound))
                    .map_or_default(|planned| format!("{} + ", planned.trait_name))
            };
            let key_bound = if facts.record_keys.contains(param.name) {
                format!("{KEY_BOUNDS} + ")
            } else if key_bounds.contains(&(function.id, param.name)) {
                "SmeltJsKeyEq + ".to_owned()
            } else {
                String::new()
            };
            mir.symbols
                .get(param.name)
                .map(|name| {
                    format!(
                        "{}: {bound_trait}{key_bound}{type_param_bounds}",
                        crate::names::type_param(name)
                    )
                })
                .ok_or_else(|| EmitError::new("function type parameter has unknown symbol"))
        })
        .collect()
}

/// Whether `function` is a function whose OWN type parameters may become Rust
/// generics: a free function, or a class method or static method declaring
/// its own (`map<U>(f: (x: T) => U): U[]`).
///
/// A method that is also a virtual slot (overridden by a subclass, abstract, or
/// read as a value through `this.m`) is excluded: the slot stores the method as
/// an `Rc<dyn Fn(..)>` field (`decls::virtual_methods`), and a trait object
/// cannot be generic over the method's own parameters, so such a method keeps
/// its erased signature. A constructor takes its class's parameters only.
pub(crate) fn may_declare_own_generics(mir: &Mir, function: &MirFunction) -> bool {
    match function.origin {
        smelt_mir::HirOrigin::Body(_) => true,
        smelt_mir::HirOrigin::ClassStaticMethod { .. } => !function.type_params.is_empty(),
        smelt_mir::HirOrigin::ClassMethod { class, method, .. } => {
            !function.type_params.is_empty() && !method_is_virtual_slot(mir, class, method)
        }
        smelt_mir::HirOrigin::ClassConstructor { .. } => false,
    }
}

/// Whether the method `method` of `class` is dispatched through a callable
/// slot anywhere in `class`'s hierarchy: a slot field of that name on the
/// class, any ancestor or any descendant.
fn method_is_virtual_slot(mir: &Mir, class: Symbol, method: Symbol) -> bool {
    let method_name = mir.symbols.get(method);
    mir.classes.iter().any(|candidate| {
        let related = crate::classes::class_chain_contains(mir, candidate.name, class)
            || crate::classes::class_chain_contains(mir, class, candidate.name);
        related
            && crate::classes::own_virtual_slot_names(mir, candidate)
                .into_iter()
                .any(|slot| slot == method || mir.symbols.get(slot) == method_name)
    })
}
