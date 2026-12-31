//! Emission of a generated class's *prototype-carried* members.
//!
//! # Why this exists
//!
//! Erasing a class instance to [`SmeltUnknown`] used to keep only its fields
//! and the hidden `__smelt_class` provenance marker. Its methods were dropped
//! outright, because MIR has no method-as-value node: nothing in HIR or MIR
//! names "the `has` method of `CustomCache`, bound to this receiver". So an
//! erased instance answered `undefined` for every method read, and the erased
//! call site quietly substituted a fabricated default (`|_| false`,
//! `|_| SmeltUnknown::Null`). es-toolkit's `memoize` reads `cache.has` /
//! `cache.get` / `cache.set` off an erased custom cache; every read missed,
//! nothing was ever stored, and the failure was silent.
//!
//! In JavaScript those members live on the prototype, not on the instance. The
//! generated runtime already models exactly that: `smelt_get_object_field`
//! falls back from `field` to `__smelt_proto:{field}`, and enumeration,
//! structural equality, hashing and JSON all skip the `__smelt_proto:` prefix.
//! This module fills that slot for user classes by emitting, per class, one
//! inherent method
//!
//! ```ignore
//! fn __smelt_proto_entries(&self) -> Vec<(String, SmeltUnknown)>
//! ```
//!
//! that builds one erased, receiver-bound adapter per eligible method, keyed
//! under [`METHOD_KEY_PREFIX`]. Both
//! erasure paths (the inline `class_unknown_object_expr` adapter and the
//! generated `IntoSmeltUnknown` impl) append its result, so an instance erases
//! the same way whichever path the emitter took.
//!
//! # Why an adapter rather than a value node
//!
//! A hand-writing Rust team would not erase `CustomCache` at all — it would
//! stay a concrete struct. The erasure only happens because the *consumer*
//! (`memoize`'s `cache` parameter) is genuinely dynamic. The adapter is the
//! boundary shim that team would write at that seam: it coerces each argument
//! in from the tagged carrier, calls the real typed method, and erases the
//! typed result back out. Every eligible method keeps its precise Rust
//! signature; only the seam is tagged.
//!
//! # Eligibility
//!
//! [`method_is_proto_eligible`] is deliberately a *whitelist*, and a method it
//! rejects is simply absent rather than routed through a fabricated value.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are shared with the parent module and the emitter shards"
)]

use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use smelt_hir::{FunctionType, Type, TypeId};
use smelt_mir::{FuncId, HirOrigin, LocalId, Mir, MirClass, MirFunction};
use std::collections::HashSet;

use crate::emitter::taken_arguments::{REMAINING, given_or_undefined, take};
use crate::emitter::{EmitContext, method_mutates_this};
use crate::{
    EmitError,
    classes::effective_class_methods,
    emitter::record_coercion::{
        record_field_unknown_expr, type_round_trips_with, type_supports_from_unknown,
    },
};

/// Name of the generated inherent method that lists a class's prototype members.
pub(crate) const PROTO_ENTRIES_METHOD: &str = "__smelt_proto_entries";

/// Key prefix under which a class's prototype methods are stored on an erased
/// instance.
///
/// Deliberately NOT the existing `__smelt_proto:` prefix, which
/// `smelt_object_from_prototype` uses for `Object.create(proto)` results.
/// Those inherited properties are *enumerable*, so `for...in` walks them;
/// a class's methods and accessors are defined non-enumerable by the language,
/// so `for...in` must not. Sharing one prefix would have to pick one of those
/// two behaviours and be wrong about the other — remeda's `isEmptyish`, which
/// probes emptiness with a bare `for (const _ in data) return false`, caught
/// exactly that. `smelt_get_object_field` resolves both prefixes; every
/// enumeration, structural-equality, hashing and JSON view skips both.
pub(crate) const METHOD_KEY_PREFIX: &str = "__smelt_method:";

/// Prefix the frontends give a synthesized getter: `get x()` lowers to an
/// ordinary method named `__smelt_get_x`. It is published under the property's
/// own name as an accessor record, which a member read runs.
pub(crate) const GETTER_PREFIX: &str = "__smelt_get_";

/// Prefix of a synthesized setter, which a member READ never reaches.
pub(crate) const SETTER_PREFIX: &str = "__smelt_set_";

/// Whether `ty` can be produced from an erased `SmeltUnknown` result.
///
/// The outbound mirror of [`type_supports_from_unknown`]. `Never`, futures,
/// generators and bare function handles have no faithful erased rendering —
/// [`record_field_unknown_expr`] answers `SmeltUnknown::Null` for them, which
/// would fabricate a value rather than report one — so a method returning one
/// is not eligible. `None` (a `void` method) IS eligible: JavaScript answers
/// `undefined`, which the carrier spells exactly.
fn return_type_is_erasable(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        // An async method's promise and a generator method's iterator cross as
        // their erased handles (`SmeltUnknown::Promise`, the iterator-protocol
        // object): the payload they settle with or yield must cross too.
        Some(Type::Future(item)) => return_type_is_erasable(mir, *item),
        Some(Type::Generator {
            yield_ty,
            return_ty,
            ..
        }) => return_type_is_erasable(mir, *yield_ty) && return_type_is_erasable(mir, *return_ty),
        Some(Type::Never | Type::GeneratorResult { .. } | Type::Function(_)) | None => false,
        Some(_) => true,
    }
}

/// Whether a class method can be exposed as a bound erased prototype member.
///
/// All of the following must hold:
///
/// 1. It is a real instance method (`HirOrigin::ClassMethod`), not a
///    constructor or a static.
/// 2. Its return crosses ([`return_type_is_erasable`]): an `async` method's
///    promise and a generator method's iterator cross as their erased handles,
///    so either kind qualifies when what it settles with or yields does.
/// 3. Every parameter can be rebuilt from the erased call's arguments
///    ([`param_crosses_erased_call`]): data as the value the caller holds, a
///    callback whose own parameters and return cross the carrier by wrapping
///    the erased function, a trailing rest list from the remaining arguments.
/// 4. Its return type has a faithful erased rendering
///    ([`return_type_is_erasable`]).
/// 5. Its receiver is `&self`. A by-value class whose method takes `&mut self`
///    would mutate the adapter's captured *clone*, silently losing the write;
///    a class actually mutated through an alias is lifted to a reference class
///    by `classify::reference_classes` and takes `&self` uniformly, so this
///    only excludes writes that were never observable through an alias anyway.
pub(crate) fn method_is_proto_eligible(
    mir: &Mir,
    context: &EmitContext,
    owner: smelt_hir::Symbol,
    function: &MirFunction,
) -> bool {
    let HirOrigin::ClassMethod { method: name, .. } = function.origin else {
        return false;
    };
    let Some(spelling) = mir.symbols.get(name) else {
        return false;
    };
    !spelling.starts_with(SETTER_PREFIX) && call_crosses_erasure(mir, context, owner, function)
}

/// Whether a call of the method `function` on a view of an instance of one of the
/// `widened` classes ([`crate::class_widening`]) may run as an erased call. The
/// method is one of the class's own or one it inherits.
pub(crate) fn method_may_run_on_a_view(
    mir: &Mir,
    widened: &HashSet<smelt_hir::Symbol>,
    function: &MirFunction,
) -> bool {
    let HirOrigin::ClassMethod { class, .. } = function.origin else {
        return false;
    };
    return_type_is_erasable(mir, function.return_ty)
        && widened
            .iter()
            .any(|name| crate::classes::is_self_or_ancestor(mir, class, *name))
}

/// Whether an erased call can run the method `function` on an instance of
/// `owner`: its result has an erased form and each of its parameters is
/// rebuilt from the call's arguments.
fn call_crosses_erasure(
    mir: &Mir,
    context: &EmitContext,
    owner: smelt_hir::Symbol,
    function: &MirFunction,
) -> bool {
    let HirOrigin::ClassMethod { class, .. } = function.origin else {
        return false;
    };
    if !return_type_is_erasable(mir, function.return_ty) {
        return false;
    }
    if method_mutates_this(function) && !context.is_reference_class(class) {
        return false;
    }
    let spelled = spells_own_parameters(mir, owner, function);
    function
        .params
        .iter()
        .enumerate()
        .skip(1)
        .all(|(index, param)| {
            local_decl(function, *param).is_some_and(|local| {
                if spelled {
                    param_crosses_erased_call(mir, context, function, index, local.ty)
                } else {
                    function.rest.is_none() && type_supports_from_unknown(mir, context, local.ty)
                }
            })
        })
}

/// Whether the adapter emitted into `owner`'s impl may spell the parameter types
/// of `function` as the method's own emitter renders them.
///
/// That emitter renders the DECLARING class's type parameters. The copy of a
/// generic class's method in a subclass's impl substitutes them, so it can only
/// convert at a type the compiler infers (`SmeltFromUnknown`).
fn spells_own_parameters(mir: &Mir, owner: smelt_hir::Symbol, function: &MirFunction) -> bool {
    let HirOrigin::ClassMethod { class, .. } = function.origin else {
        return true;
    };
    class == owner
        || crate::classes::find_class(mir, class)
            .is_some_and(|declaring| declaring.type_params.is_empty())
}

/// Whether the erased adapter can rebuild parameter `index` of `function`
/// from the erased call's arguments: data as the value the caller holds
/// ([`type_round_trips_with`]), a callback by wrapping the erased function, and
/// a trailing rest list from the remaining arguments (`proto_argument`).
///
/// A record, class instance or container enters as an argument of an ordinary
/// function does when it comes from an erased value: the object the caller
/// holds, not a copy of it, so the method may store it, compare it and write to
/// it.
fn param_crosses_erased_call(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    index: usize,
    ty: TypeId,
) -> bool {
    // A container the method would write a copy of crosses by adoption alone,
    // which a program that calls no erased value does without.
    param_can_cross(mir, context, function, index, ty)
        && (context.demand().has(Need::ArgumentAliases)
            || adoption(mir, context, function, index, ty) != Some(Adoption::OrThrow))
}

/// [`param_crosses_erased_call`] in a program that adopts untyped containers.
fn param_can_cross(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    index: usize,
    ty: TypeId,
) -> bool {
    // A record stored by value that the method mutates in place enters as
    // `&mut`. One rebuilt from the erased call is a temporary the caller cannot
    // see, so the write would be lost: such a method has no erased adapter. A
    // container is a handle, and the one recovered here is the caller's.
    if let Some(param) = function.params.get(index)
        && !matches!(
            mir.types.get(ty),
            Some(Type::List(_) | Type::Set(_) | Type::Dict(_, _))
        )
        && crate::emitter::parameter_is_mutable_reference(mir, context, function, *param)
    {
        return false;
    }
    let crosses =
        |data: TypeId| type_round_trips_with(mir, context, data, context.linked_functions());
    if function.rest == Some(index) {
        return matches!(mir.types.get(ty), Some(Type::List(item))
            if crosses(*item)
                || matches!(mir.types.get(*item), Some(Type::Function(_))));
    }
    match callback_parameter(mir, ty) {
        Some(callback) => {
            !callback.is_async
                && callback
                    .params
                    .iter()
                    .all(|param| crosses(*param))
                // A `void` callback answers nothing to convert, and a `never`
                // one (it always throws) answers nothing at all: its
                // rendering is the erased carrier itself.
                && (matches!(
                    mir.types.get(callback.return_ty),
                    Some(Type::None(_) | Type::Never)
                ) || crosses(callback.return_ty))
        }
        None => crosses(ty),
    }
}

/// How the erased adapter of `function` takes the untyped containers of the
/// argument of parameter `index`.
///
/// An erased array, `Map`, `Set` or dictionary no typed code has seen yet has no
/// typed store: converting it builds one. The method must get the caller's
/// object, so while the adapter converts such an argument the untyped value
/// becomes a view of the typed container (`smelt_adopt_containers`). A flat list
/// the method only reads needs none of it, nor does a record or class
/// instance, which is recovered as the object itself.
fn adoption(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    index: usize,
    ty: TypeId,
) -> Option<Adoption> {
    if callback_parameter(mir, ty).is_some() {
        return None;
    }
    let rest = function.rest == Some(index);
    let data = match mir.types.get(ty) {
        Some(Type::List(item)) if rest => *item,
        _ => ty,
    };
    if !holds_copied_container(mir, data, &mut HashSet::new()) {
        return None;
    }
    let flat_list = matches!(mir.types.get(ty), Some(Type::List(item))
        if !holds_copied_container(mir, *item, &mut HashSet::new()));
    if !rest
        && flat_list
        && context.read_only_arguments(mir).argument_is_read_only(
            function.id,
            index,
            function.params.len(),
        )
    {
        return None;
    }
    let written = function.params.get(index).is_some_and(|param| {
        crate::emitter::parameter_is_mutable_reference(mir, context, function, *param)
    });
    Some(
        if !written && type_supports_from_unknown(mir, context, data) {
            Adoption::OrCopy
        } else {
            Adoption::OrThrow
        },
    )
}

/// What happens to an untyped container that holds more than its typed form
/// can say, so that it cannot become a view of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Adoption {
    /// The method gets a copy.
    OrCopy,
    /// The call throws a `TypeError`: the method would write to a copy.
    OrThrow,
}

/// The types of the class methods' parameters that hold their data in a
/// container ([`holds_copied_container`]), and of the fields that do in the
/// interfaces inside them: such a record is converted with its containers.
pub(crate) fn method_containers(mir: &Mir) -> HashSet<TypeId> {
    let mut containers = HashSet::new();
    let mut pending = mir
        .functions
        .iter()
        .filter(|function| is_class_method(function))
        .flat_map(|function| {
            function
                .params
                .iter()
                .filter_map(|param| local_decl(function, *param).map(|local| local.ty))
        })
        .collect::<Vec<_>>();
    let mut seen = HashSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty) {
            continue;
        }
        if holds_copied_container(mir, ty, &mut HashSet::new()) {
            containers.insert(ty);
        }
        match mir.types.get(ty) {
            Some(Type::Class { name, .. }) => {
                if let Some(interface) = mir.interface_named(*name) {
                    pending.extend(
                        crate::classes::effective_interface_fields(mir, interface)
                            .into_iter()
                            .map(|field| field.ty),
                    );
                }
            }
            // What a callback takes and answers is converted by its adapter.
            Some(Type::Function(_)) | None => {}
            Some(other) => pending.extend(other.children()),
        }
    }
    containers
}

/// Whether `function` is an instance or a static method of a class.
const fn is_class_method(function: &MirFunction) -> bool {
    matches!(
        function.origin,
        HirOrigin::ClassMethod { .. } | HirOrigin::ClassStaticMethod { .. }
    )
}

/// Whether an untyped container may become the typed one built from it: an
/// argument some class method's adapter adopts ([`adoption`]), or a value written
/// through a live object's erased view into a property that holds containers.
///
/// Only a call of an erased value runs an adapter with an argument.
pub(crate) fn program_adopts_arguments(mir: &Mir, context: &EmitContext) -> bool {
    if !context.demand().has(Need::Unknown) {
        return false;
    }
    let calls = crate::emitter::live_view::hands_to_erased_calls(mir, |_| true);
    if (calls || context.erased_view_write_through())
        && crate::emitter::live_view::live_field_types(mir, context)
            .into_iter()
            .any(|held| holds_copied_container(mir, held, &mut HashSet::new()))
    {
        return true;
    }
    calls
        && mir.functions.iter().any(|function| {
            is_class_method(function)
                && function.params.iter().enumerate().any(|(index, param)| {
                    local_decl(function, *param).is_some_and(|local| {
                        param_can_cross(mir, context, function, index, local.ty)
                            && adoption(mir, context, function, index, local.ty).is_some()
                    })
                })
        })
}

/// Whether a value of type `ty` holds a container an erased one is copied into.
///
/// A list or dictionary of erased values shares the erased store and is not
/// one; nor is what a class instance holds, which is recovered whole.
fn holds_copied_container(mir: &Mir, ty: TypeId, seen: &mut HashSet<TypeId>) -> bool {
    if !seen.insert(ty) {
        return false;
    }
    match mir.types.get(ty) {
        Some(Type::List(item) | Type::Set(item) | Type::Dict(_, item)) => {
            !matches!(mir.types.get(*item), Some(Type::Unknown))
        }
        Some(Type::JsMap(..)) => true,
        Some(Type::Optional(item, _)) => holds_copied_container(mir, *item, seen),
        Some(Type::Tuple(items) | Type::Union(items)) => items
            .iter()
            .any(|item| holds_copied_container(mir, *item, seen)),
        Some(Type::Class { name, .. }) => mir.interface_named(*name).is_some_and(|interface| {
            crate::classes::effective_interface_fields(mir, interface)
                .into_iter()
                .any(|field| holds_copied_container(mir, field.ty, seen))
        }),
        _ => false,
    }
}

/// The callback a parameter of type `ty` takes: a function, or an optional one
/// (`handler = fallback`, `handler?: ..`), whose absent argument (`undefined`)
/// rebuilds as `None`. `None` for a parameter that takes data.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only `Type::Function`, directly or under `Type::Optional`, is a callback parameter"
)]
fn callback_parameter(mir: &Mir, ty: TypeId) -> Option<&FunctionType> {
    match mir.types.get(ty)? {
        Type::Function(callback) => Some(callback),
        Type::Optional(inner, _) => match mir.types.get(*inner)? {
            Type::Function(callback) => Some(callback),
            _ => None,
        },
        _ => None,
    }
}

/// The `Function.prototype.length` of a class method read as a value.
///
/// Rule (ECMA-262 `FunctionLength`): the count of formal parameters before the
/// first default or rest parameter, fixed when the method is defined; reading
/// it off an instance (`k.m`) and passing the value on never changes it. The
/// receiver is no formal parameter. A method taken as a value is an erased
/// adapter linked to the method's canonical identity, so the length is
/// recorded on that identity, where every handle to the value reads it.
pub(crate) fn method_length(function: &MirFunction) -> usize {
    // The receiver is parameter 0 of the emitted method, never a formal one.
    function
        .length
        .or(function.required_params)
        .unwrap_or_else(|| {
            function
                .rest
                .unwrap_or(function.params.len())
                .saturating_sub(1)
        })
}

/// The prelude expression yielding the canonical identity of one class method.
///
/// A method reference read off an instance has to capture its receiver to stay
/// callable, so every read allocates a fresh `Rc` and reference equality on the
/// allocation address answers `false`. JavaScript disagrees: the method lives
/// once on the prototype, so `a.m === b.m === C.prototype.m`. Linking each
/// freshly built adapter to ONE canonical id per (defining class, method) makes
/// the generated answer match — while `a.m.bind(a)` stays a distinct value,
/// because binding builds a wrapper that is never linked here.
///
/// Keyed by the *defining* class, taken from the method's [`HirOrigin`], so a
/// method a subclass inherits resolves to the same identity as the base's own
/// read — again exactly the prototype-chain answer.
pub(crate) fn method_identity_expr(
    mir: &Mir,
    function: &MirFunction,
) -> Result<Option<RustExpr>, EmitError> {
    let HirOrigin::ClassMethod { class, method, .. } = function.origin else {
        return Ok(None);
    };
    let class_name = mir
        .symbols
        .get(class)
        .ok_or_else(|| EmitError::new("class method references an unknown class symbol"))?;
    let method_name = mir
        .symbols
        .get(method)
        .ok_or_else(|| EmitError::new("class method references an unknown symbol"))?;
    let key = format!("{class_name}::{method_name}");
    Ok(Some(RustExpr::chain(format!(
        "smelt_method_identity({key:?})"
    ))))
}

/// Render the erased adapter expression for one eligible method.
///
/// The adapter captures a receiver handle (`self.clone()` — an `Rc` bump for a
/// reference class, a struct copy for a value class whose methods cannot
/// mutate), coerces each positional argument in through `SmeltFromUnknown`
/// (padding missing arguments with `undefined`, as JavaScript does), calls the
/// real typed method, and erases the typed result back out. `owner` is the class
/// whose instance it is read off: the method's own, or one inheriting it.
fn method_adapter(
    mir: &Mir,
    context: &EmitContext,
    owner: smelt_hir::Symbol,
    function: &MirFunction,
    rust_method: &str,
) -> Result<RustExpr, EmitError> {
    erased_callable_adapter(
        mir,
        context,
        owner,
        function,
        &MethodReceiver::Instance,
        rust_method,
    )
}

/// What an erased adapter calls its method on.
enum MethodReceiver {
    /// An instance method: the adapter captures `self` and skips the `this`
    /// parameter.
    Instance,
    /// A static method, called as an associated function of this Rust type;
    /// a static method that uses `this` also takes the receiver class
    /// (`crate::static_receiver`), the second field.
    Static(String, Option<String>),
    /// A prototype method: the adapter recovers its receiver from the
    /// dynamically scoped `this` the call installs, so one function serves
    /// every instance (and an `Object.create(C.prototype)` object).
    This,
}

/// The erased adapter for one method: arguments in through
/// `SmeltFromUnknown`, the typed call, the result erased back out. `owner` is the
/// class whose `impl` holds the adapter.
fn erased_callable_adapter(
    mir: &Mir,
    context: &EmitContext,
    owner: smelt_hir::Symbol,
    function: &MirFunction,
    receiver: &MethodReceiver,
    rust_method: &str,
) -> Result<RustExpr, EmitError> {
    let skipped = match receiver {
        MethodReceiver::Instance | MethodReceiver::This => 1,
        MethodReceiver::Static(..) => 0,
    };
    let mut args = Vec::new();
    // Callback, rest and mutated parameters are spelled by the method's own signature,
    // which only its emitter knows (`FunctionEmitter::erased_proto_argument`).
    let mut method_emitter = match receiver {
        MethodReceiver::Instance | MethodReceiver::This
            if crate::classes::inherited_member_declaring_class(mir, function, owner).is_some() =>
        {
            crate::emitter::FunctionEmitter::inherited_copy(mir, context, function, owner)?
        }
        MethodReceiver::Instance | MethodReceiver::This | MethodReceiver::Static(..) => {
            crate::emitter::FunctionEmitter::new(mir, context, function)?
        }
    };
    let mut generics_erased = false;
    // The method as the source spells it, for the errors its arguments raise.
    let source_name = mir
        .names
        .get(function.name)
        .or_else(|| mir.symbols.get(function.name))
        .unwrap_or(rust_method);
    for (index, (position, param)) in function.params.iter().enumerate().skip(skipped).enumerate() {
        let local = local_decl(function, *param)
            .ok_or_else(|| EmitError::new("class method parameter has no local declaration"))?;
        let is_rest = function.rest == Some(position);
        let is_borrowed = method_emitter.takes_mutable_reference(*param)?;
        // A reference record is the object the caller holds, which the method's
        // emitter recovers as it does for an argument of a function.
        let holds_reference = !type_supports_from_unknown(mir, context, local.ty);
        let adopts = adoption(mir, context, function, position, local.ty)
            .filter(|_| context.demand().has(Need::ArgumentAliases));
        let adopting = |value: String| match adopts {
            Some(adoption) => format!(
                "{{ let _smelt_adopts = smelt_adopt_containers({source_name:?}, {number}, {copies}); {value} }}",
                number = index.saturating_add(1),
                copies = adoption == Adoption::OrCopy,
            ),
            None => value,
        };
        if is_borrowed && !spells_own_parameters(mir, owner, function) {
            // The compiler infers the type the declaring class's parameter has here.
            args.push(RustExpr::atom(format!(
                "&mut ({})",
                adopting(format!(
                    "SmeltFromUnknown::smelt_from_unknown({})",
                    given_or_undefined(index).delimited()
                ))
            )));
            continue;
        }
        if is_rest || is_borrowed || holds_reference {
            let erased = if is_rest {
                // The remaining arguments, as the array JavaScript binds.
                format!("SmeltUnknown::Array(SmeltArray::new({REMAINING}.collect::<Vec<_>>()))")
            } else {
                given_or_undefined(index).into_string()
            };
            // The adapter is the erased boundary of a method that may declare
            // its own Rust generics (`map<U>`): it spells none of them, so
            // they instantiate at `SmeltUnknown`.
            if !generics_erased {
                method_emitter.erase_own_generics();
                generics_erased = true;
            }
            args.push(RustExpr::atom(
                method_emitter.erased_proto_argument(*param, &erased, adopting)?,
            ));
            continue;
        }
        // The parameter's TYPE decides how it is recovered: the blanket
        // `SmeltFromUnknown` does not compile for a parameter type that has no such
        // impl. See `record_field_from_unknown_expr`.
        let value = crate::emitter::record_coercion::record_field_from_unknown_expr(
            mir,
            &given_or_undefined(index),
            local.ty,
        )?;
        let recovered = if adopts.is_some() {
            RustExpr::atom(adopting(value.into_string()))
        } else {
            value
        };
        args.push(method_emitter.given_to(function, Some(*param), recovered));
    }
    // A throwing method returns `Result<_, Box<dyn Error>>`; the erased
    // callback's own return type is the same `Result`, so the `?` propagates
    // the thrown value across the seam rather than swallowing it.
    // An async method's throw settles its promise: the Rust method returns
    // the `SmeltFuture` itself, never a `Result`, so nothing is propagated here.
    // A generator or async method's throw surfaces through what it returns
    // (a resume of the generator, the settling of the promise), never as a
    // `Result` of the call itself, so nothing is propagated for either.
    let returns_future = function.is_async && !function.is_generator;
    let try_operator = if function.can_throw && !function.is_async && !function.is_generator {
        "?"
    } else {
        ""
    };
    let (capture, callee) = match receiver {
        MethodReceiver::Instance => (
            "let smelt_receiver = self.clone(); ",
            "smelt_receiver.".to_owned(),
        ),
        MethodReceiver::Static(class, _) => ("", format!("{class}::")),
        MethodReceiver::This => ("", "smelt_receiver.".to_owned()),
    };
    let recover = if matches!(receiver, MethodReceiver::This) {
        "let smelt_receiver: Self = SmeltFromUnknown::smelt_from_unknown(smelt_this()); "
    } else {
        ""
    };
    let mut turbofish = crate::emitter::FunctionEmitter::new(mir, context, function)?
        .erased_own_generics_turbofish()?;
    // The receiver class leads a receiver-generic static method's arguments
    // and generics; the generic is inferred from the argument.
    if let MethodReceiver::Static(_, Some(receiver_type)) = receiver {
        args.insert(
            0,
            RustExpr::atom(crate::static_receiver::receiver_argument(receiver_type)),
        );
        if let Some(rest) = turbofish.strip_prefix("::<") {
            turbofish = format!("::<_, {rest}");
        }
    }
    let call = format!(
        "{callee}{rust_method}{turbofish}({}){try_operator}",
        args.join(", ")
    );
    let result = if returns_future {
        // An async method's MIR return is what its promise settles with; the
        // Rust method hands back the `SmeltFuture` of it, which crosses as an
        // erased promise of that payload. An async GENERATOR method returns
        // its generator (`Type::Generator`), which erases below like any value.
        method_emitter
            .erased_future_text(&RustExpr::path("smelt_result"), function.return_ty)?
            .into_string()
    } else if let Some(Type::None(absence)) = mir.types.get(function.return_ty) {
        // A `void` method evaluates to `undefined` in JavaScript; one typed
        // exactly `null` returns `JsNull`, which crosses as its own tag.
        match absence {
            smelt_hir::Absence::Undefined => {
                "{ let () = smelt_result; SmeltUnknown::Undefined }".to_owned()
            }
            smelt_hir::Absence::Null | smelt_hir::Absence::Declined => {
                "{ let JsNull = smelt_result; SmeltUnknown::Null }".to_owned()
            }
        }
    } else if matches!(
        mir.types.get(function.return_ty),
        Some(Type::Future(_) | Type::Generator { .. })
    ) || (context.demand().has(Need::ArgumentAliases)
        && spells_own_parameters(mir, owner, function)
        && holds_copied_container(mir, function.return_ty, &mut HashSet::new()))
        || matches!(
            mir.types.get(function.return_ty),
            Some(Type::Class { name: returned, args: returned_args }) if returned_args.is_empty()
                && crate::classes::find_class(mir, *returned).is_some_and(|returned_class| returned_class.type_params.is_empty())
        )
    {
        // A container a method answers may be its argument or its own field: it
        // crosses as a view of itself, in a program that adopts containers.
        //
        // A (non-generic) class instance crosses as an instance: with its
        // class marker and its prototype-carried methods, as every other
        // erasure of it does (`FunctionEmitter::erase`). The record
        // projection alone dropped them, so `K.build(1).describe()` through
        // an erased class value found no method. A generic class keeps the
        // projection: its inline erasure needs the caller's render scope.
        //
        // In the `impl` of a subclass the type parameters of a generic base
        // have no name: the result is of the type the subclass gives them.
        let copy = (!spells_own_parameters(mir, owner, function))
            .then(|| crate::classes::substituted_inherited_member(mir, function, owner))
            .flatten();
        match &copy {
            Some(inherited) => {
                crate::emitter::FunctionEmitter::inherited_copy(mir, context, inherited, owner)?
                    .erased_value_text(&RustExpr::path("smelt_result"), inherited.return_ty)?
            }
            None => method_emitter
                .erased_value_text(&RustExpr::path("smelt_result"), function.return_ty)?,
        }
        .into_string()
    } else {
        record_field_unknown_expr(mir, &RustExpr::path("smelt_result"), function.return_ty)?
            .into_string()
    };
    // The adapter is a fresh allocation per erasure, but it denotes the ONE
    // prototype method; link it to that method's canonical identity so
    // `instance.m === OtherInstance.m` answers `true` as it does in JavaScript.
    // An own-property method (decision F) is the instance's own function:
    // its identity is minted per instance cell instead.
    let identity = match (receiver, context.own_method_identity_key(mir, function)?) {
        (MethodReceiver::Instance, Some(key)) => Some(RustExpr::chain(format!(
            "smelt_own_method_identity(&self.0, {key:?})"
        ))),
        _ => method_identity_expr(mir, function)?,
    };
    let given = function.params.len().saturating_sub(skipped);
    let taken = take(given.saturating_sub(usize::from(function.rest.is_some())));
    let body = format!(
        "{{ {capture}\
         move |smelt_args: Vec<SmeltUnknown>| {{ let _ = &smelt_args; {taken}{recover}\
         let smelt_result = {call}; Ok({result}) }} }}"
    );
    // Renamed rather than shadowed: the unwrapped value is what the identity
    // link takes, and `shadow_unrelated` reads a same-name rebind here as a
    // second, unrelated binding.
    let Some(identity_key) = identity else {
        return Ok(RustExpr::atom(format!(
            "SmeltUnknown::Function(::std::rc::Rc::new({body}))"
        )));
    };
    Ok(RustExpr::atom(format!(
        "{{ let smelt_method: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = ::std::rc::Rc::new({body}); \
         smelt_link_function_identity_key(&smelt_method, {identity_key}); {register}(&smelt_method, {length}.0); SmeltUnknown::Function(smelt_method) }}",
        identity_key = identity_key.delimited(),
        register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE,
        length = method_length(function)
    )))
}

/// Key of a class's erased constructor entry, which `smelt_construct_like`
/// builds through for `new value.constructor(args)` on an erased instance.
pub(crate) const CONSTRUCTOR_KEY: &str = "__smelt_method:constructor";

/// Whether `mir` can build an instance through its erased constructor:
/// `new value.constructor()` anywhere, or a reflective prototype read
/// (`Object.getPrototypeOf`, `__proto__`), whose `constructor` es-toolkit's
/// `clone` takes and calls with `new` (docs/design/class-prototypes.md).
fn program_constructs_like(mir: &Mir, context: &EmitContext) -> bool {
    *context.constructs_like.get_or_init(|| {
        let bodies = mir
            .functions
            .iter()
            .map(|function| &function.blocks)
            .chain(mir.closures.iter().map(|closure| &closure.blocks));
        let mut found = false;
        for blocks in bodies {
            for block in blocks {
                found |= block.statements.iter().any(|statement| {
                    matches!(
                        statement,
                        smelt_mir::Statement::Assign {
                            value: smelt_mir::Rvalue::ConstructLike { .. }
                                | smelt_mir::Rvalue::PrototypeSentinel { .. },
                            ..
                        }
                    )
                });
            }
        }
        found
    })
}

/// The constructor of `class` as an erased function building a new instance,
/// when the program needs one and every constructor parameter can be rebuilt
/// from the erased carrier. A generic or abstract class has none: no `new`
/// can be spelled without its type arguments.
fn constructor_adapter(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Option<RustExpr>, EmitError> {
    if !program_constructs_like(mir, context)
        || !class.type_params.is_empty()
        || matches!(class.kind, smelt_hir::ClassKind::Abstract)
        // The class value of its evaluation builds it, with that frame.
        || !crate::emitter::statics_frame::owner_frame_entries(mir, context, class).is_empty()
    {
        return Ok(None);
    }
    let Some(self_ty) = crate::classes::class_self_type(mir, class.name) else {
        return Ok(None);
    };
    let constructor = class.constructor.and_then(|id| function_by_id(mir, id));
    let mut args = Vec::new();
    if let Some(function) = constructor {
        if function.rest.is_some() || function.is_async {
            return Ok(None);
        }
        for (index, param) in function.params.iter().enumerate() {
            let Some(local) = local_decl(function, *param) else {
                return Ok(None);
            };
            if !type_supports_from_unknown(mir, context, local.ty) {
                return Ok(None);
            }
            args.push(
                crate::emitter::record_coercion::record_field_from_unknown_expr(
                    mir,
                    &given_or_undefined(index),
                    local.ty,
                )?,
            );
        }
    }
    let try_operator = if constructor.is_some_and(|function| function.can_throw) {
        "?"
    } else {
        ""
    };
    let built = record_field_unknown_expr(mir, &RustExpr::path("smelt_built"), self_ty)?;
    Ok(Some(RustExpr::atom(format!(
        "SmeltUnknown::Function(::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {{ let _ = &smelt_args; {}let smelt_built = Self::new({}){try_operator}; Ok({built}) }}))",
        take(args.len()),
        args.join(", "),
        built = built.delimited()
    ))))
}

/// The methods a class's prototype object carries, as `(key, adapter)` pairs:
/// every eligible plain method (not an accessor) of the class, inherited ones
/// included, as a `this`-taking erased function ([`MethodReceiver::This`]).
///
/// Empty for a class whose receiver cannot be recovered from the erased
/// carrier: a generic class (no `Self` without type arguments), an abstract
/// one (no instance of its own type), or one with no `SmeltFromUnknown`. Such
/// a class keeps only its instances' receiver-bound adapters. See
/// docs/design/class-prototypes.md, section 7.
fn prototype_method_entries(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Vec<(String, RustExpr)>, EmitError> {
    if !class.type_params.is_empty() || matches!(class.kind, smelt_hir::ClassKind::Abstract) {
        return Ok(Vec::new());
    }
    let Some(self_ty) = crate::classes::class_self_type(mir, class.name) else {
        return Ok(Vec::new());
    };
    // A reference class recovers its live instance from an erased view
    // (`reference_origin`), which is exactly the receiver a method mutates.
    if !context.is_reference_class(class.name) && !type_supports_from_unknown(mir, context, self_ty)
    {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for method in effective_class_methods(mir, class) {
        let Some(function) = function_by_id(mir, method) else {
            continue;
        };
        let HirOrigin::ClassMethod { method: name, .. } = function.origin else {
            continue;
        };
        let Some(source_name) = mir.names.get(name).or_else(|| mir.symbols.get(name)) else {
            continue;
        };
        if source_name.starts_with(SETTER_PREFIX)
            || source_name.starts_with(GETTER_PREFIX)
            || !method_is_proto_eligible(mir, context, class.name, function)
        {
            continue;
        }
        let Some(rust_method) = context.names().method(name) else {
            continue;
        };
        // A method an instance class below overrides forwards to the
        // override; the prototype's method is this class's own body, which
        // its non-forwarding copy carries (`prototype_own_copies`).
        let callee = if crate::class_polymorphism::method_overridden_below(
            mir,
            context.polymorphic_classes(),
            class.name,
            name,
        ) {
            crate::classes::super_copy_name(context, function)
                .ok_or_else(|| EmitError::new("class method has no planned copy name"))?
        } else {
            rust_method.as_str().to_owned()
        };
        let adapter = erased_callable_adapter(
            mir,
            context,
            class.name,
            function,
            &MethodReceiver::This,
            &callee,
        )?;
        entries.push((format!("{METHOD_KEY_PREFIX}{source_name}"), adapter));
    }
    Ok(entries)
}

/// The methods `class`'s prototype object names whose own body a subclass
/// overrides: each is emitted once more in the class's `impl`, under its
/// [`crate::classes::super_copy_name`], without the dispatch to the override
/// (see [`crate::class_polymorphism::method_overridden_below`]). So is one that
/// a value holds and a call runs on another instance. Empty when the program
/// does neither.
pub(crate) fn prototype_own_copies(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Vec<FuncId>, EmitError> {
    let on_prototype = class_has_prototype_methods(mir, context, class)?;
    let as_values = context.demand().has(Need::MethodReceivers);
    if !on_prototype && !as_values {
        return Ok(Vec::new());
    }
    let mut copies = Vec::new();
    for method in effective_class_methods(mir, class) {
        let Some(function) = function_by_id(mir, method) else {
            continue;
        };
        let HirOrigin::ClassMethod { method: name, .. } = function.origin else {
            continue;
        };
        let Some(source_name) = mir.names.get(name).or_else(|| mir.symbols.get(name)) else {
            continue;
        };
        let named = on_prototype && method_is_proto_eligible(mir, context, class.name, function);
        // A method taken as a value runs its own body on what its call names.
        let taken =
            as_values && smelt_mir::this_channel::method_asks_for_receiver(mir, class.name, name);
        if source_name.starts_with(SETTER_PREFIX)
            || source_name.starts_with(GETTER_PREFIX)
            || !(named || taken)
        {
            continue;
        }
        if crate::class_polymorphism::method_overridden_below(
            mir,
            context.polymorphic_classes(),
            class.name,
            name,
        ) {
            copies.push(method);
        }
    }
    Ok(copies)
}

/// Whether `class` gets a `__smelt_prototype_methods` function, which the
/// runtime's `program_classes` table then names.
pub(crate) fn class_has_prototype_methods(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<bool, EmitError> {
    Ok(context.demand().has(Need::ClassPrototypeMethods)
        && !prototype_method_entries(mir, context, class)?.is_empty())
}

/// Emit the `__smelt_prototype_methods` associated function of a class: the
/// methods its prototype object carries (see [`prototype_method_entries`]).
///
/// `None` when the class has none, or when the program never reaches a class
/// prototype reflectively (`Need::ClassPrototypeMethods`): a class used only
/// through its static type pays nothing for this.
///
/// # Dynamic boundary
///
/// Each entry is a `SmeltUnknown`-typed method, and that is a genuine dynamic
/// boundary, not avoidable erasure. The builder only exists for a program that
/// reaches a class prototype by reflection: `Object.getPrototypeOf(x)`,
/// `Object.create(proto)`, `Object.setPrototypeOf`, or `C.prototype` read off
/// an erased class value. Every such read hands the program a value whose
/// static type is `unknown` (the prototype), and the program then looks a
/// method up on it, or on an object linked to it, BY STRING NAME
/// (`proto.speak`, `Object.create(proto).bark()`). Which class's prototype that
/// is, and so which methods it carries, is a run-time fact of the value:
/// es-toolkit's `clone` reaches the prototype of whatever instance it was
/// handed. No concrete struct, generated union arm or scoped generic can name
/// that method set ahead of time, and the receiver is supplied by the call
/// through the `this` channel, itself a boundary. Each adapter is the explicit
/// boundary shim the policy asks for: `SmeltFromUnknown` recovers the typed
/// receiver, the real typed method runs, and the result is erased back out.
/// Where the class IS statically known, the call stays a typed method call and
/// none of this is emitted. Both sides are pinned by
/// `prototype_methods_exist_only_for_reflection` in
/// `src/tests/class_prototype_methods_tests.rs`.
pub(crate) fn class_prototype_methods_fn(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Option<String>, EmitError> {
    if !context.demand().has(Need::ClassPrototypeMethods) {
        return Ok(None);
    }
    let entries = prototype_method_entries(mir, context, class)?;
    if entries.is_empty() {
        return Ok(None);
    }
    let mut out = String::new();
    out.push_str("    /// The methods this class's prototype object carries, as `this`-taking erased functions.\n");
    out.push_str("    #[allow(dead_code)]\n");
    out.push_str(&format!(
        "    pub(crate) fn {}() -> Vec<(String, SmeltUnknown)> {{\n",
        smelt_stdlib::runtime_symbols::boundary::PROTOTYPE_METHODS
    ));
    out.push_str("        Vec::from([\n");
    for (key, adapter) in entries {
        out.push_str(&format!(
            "            ({key:?}.to_owned(), {adapter}),\n",
            adapter = adapter.delimited()
        ));
    }
    out.push_str("        ])\n    }\n");
    Ok(Some(out))
}

/// The method of `class`, or of a base, spelled `prefix` and `property`.
fn accessor_of<'mir>(
    mir: &'mir Mir,
    class: &MirClass,
    prefix: &str,
    property: &str,
) -> Option<&'mir MirFunction> {
    effective_class_methods(mir, class)
        .into_iter()
        .filter_map(|method| function_by_id(mir, method))
        .find(|function| {
            matches!(function.origin, HirOrigin::ClassMethod { method, .. }
                if mir.names.get(method).or_else(|| mir.symbols.get(method))
                    .and_then(|name| name.strip_prefix(prefix)) == Some(property))
        })
}

/// The getter of `property` an instance of `class` has.
fn getter_of<'mir>(mir: &'mir Mir, class: &MirClass, property: &str) -> Option<&'mir MirFunction> {
    accessor_of(mir, class, GETTER_PREFIX, property)
}

/// The setter of `property` an instance of `class` has.
pub(crate) fn setter_of<'mir>(
    mir: &'mir Mir,
    class: &MirClass,
    property: &str,
) -> Option<&'mir MirFunction> {
    accessor_of(mir, class, SETTER_PREFIX, property)
}

/// The setter `function` of `class` as the erased function a write through an
/// instance's erased view calls (`smelt_object_put` in the runtime).
fn setter_adapter(
    mir: &Mir,
    context: &EmitContext,
    class: smelt_hir::Symbol,
    function: &MirFunction,
) -> Result<RustExpr, EmitError> {
    let HirOrigin::ClassMethod { method: name, .. } = function.origin else {
        return Err(EmitError::new("a setter is a class method"));
    };
    if !call_crosses_erasure(mir, context, class, function) {
        return Ok(RustExpr::chain(format!(
            "smelt_unbridged_member({:?})",
            mir.names
                .get(name)
                .or_else(|| mir.symbols.get(name))
                .unwrap_or("setter")
        )));
    }
    let rust_method = context
        .names()
        .method(name)
        .ok_or_else(|| EmitError::new("class method has no planned Rust name"))?
        .as_str()
        .to_owned();
    method_adapter(mir, context, class, function, &rust_method)
}

/// The entry of a getter-only accessor that names `owner`, the class declaring it, which
/// JavaScript names when it refuses a write; `None` when that is `class` itself, which
/// the instance names.
fn declaring_class_entry(mir: &Mir, class: &MirClass, owner: smelt_hir::Symbol) -> Option<String> {
    (owner != class.name).then(|| {
        format!(
            "(\"__smelt_declared_by\".to_owned(), SmeltUnknown::String({:?}.into()))",
            class_source_name(mir, owner)
        )
    })
}

/// Emit the `__smelt_proto_entries` inherent method for a class.
///
/// Returns `None` when the class exposes no eligible method, so a class that
/// gains nothing keeps byte-identical output.
pub(crate) fn class_proto_entries_method(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Option<String>, EmitError> {
    let mut pushes = Vec::new();
    for method in effective_class_methods(mir, class) {
        let Some(function) = function_by_id(mir, method) else {
            continue;
        };
        let HirOrigin::ClassMethod {
            class: owner,
            method: name,
            ..
        } = function.origin
        else {
            continue;
        };
        let source_name = mir
            .names
            .get(name)
            .or_else(|| mir.symbols.get(name))
            .ok_or_else(|| EmitError::new("class method references an unknown symbol"))?
            .to_owned();
        let property = source_name.strip_prefix(GETTER_PREFIX);
        // A setter crosses beside its getter, in one accessor entry.
        let setter = setter_of(mir, class, property.unwrap_or(&source_name));
        if let Some(written) = source_name.strip_prefix(SETTER_PREFIX) {
            if getter_of(mir, class, written).is_none() {
                let key = format!("{METHOD_KEY_PREFIX}{written}");
                let adapter = setter_adapter(mir, context, class.name, function)?;
                pushes.push(format!(
                    "        smelt_proto_entries.push(({key:?}.to_owned(), SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"__smelt_setter\".to_owned(), {adapter})])))));\n",
                    adapter = adapter.delimited()
                ));
            }
            continue;
        }
        if !method_is_proto_eligible(mir, context, class.name, function) {
            let member = format!(
                "{}.{}",
                class_source_name(mir, class.name),
                property.unwrap_or(&source_name)
            );
            let key = format!("{METHOD_KEY_PREFIX}{}", property.unwrap_or(&source_name));
            pushes.push(format!(
                "        smelt_proto_entries.push(({key:?}.to_owned(), smelt_unbridged_member({member:?})));\n"
            ));
            continue;
        }
        let rust_method = context
            .names()
            .method(name)
            .ok_or_else(|| EmitError::new("class method has no planned Rust name"))?
            .as_str()
            .to_owned();
        let adapter = method_adapter(mir, context, class.name, function, &rust_method)?;
        let key = format!("{METHOD_KEY_PREFIX}{}", property.unwrap_or(&source_name));
        let member = if property.is_some() {
            let setter_entry = match setter {
                Some(written) => format!(
                    ", (\"__smelt_setter\".to_owned(), {})",
                    setter_adapter(mir, context, class.name, written)?.delimited()
                ),
                None => declaring_class_entry(mir, class, owner)
                    .map_or_else(String::new, |entry| format!(", {entry}")),
            };
            format!(
                "SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"__smelt_get\".to_owned(), {adapter}){setter_entry}])))",
                adapter = adapter.delimited()
            )
        } else {
            adapter.into_string()
        };
        pushes.push(format!(
            "        smelt_proto_entries.push(({key:?}.to_owned(), {member}));\n"
        ));
    }
    pushes.extend(hidden_field_entries(mir, context, class)?);
    if let Some(contents) = crate::container_classes::contents_field(mir, class) {
        let place = format!(
            "self.0.borrow().{}",
            context.names().field_text(mir, contents.name)
        );
        let read = RustExpr::chain(place).cloned_value();
        let value = record_field_unknown_expr(mir, &read, contents.ty)?;
        pushes.push(format!(
            "        smelt_proto_entries.push(({:?}.to_owned(), {}));\n",
            crate::container_classes::CONTENTS_KEY,
            value.delimited()
        ));
    }
    for (key, value) in crate::emitter::statics_frame::owner_frame_entries(mir, context, class) {
        pushes.push(format!(
            "        smelt_proto_entries.push(({key:?}.to_owned(), {value}));\n"
        ));
    }
    if let Some(adapter) = constructor_adapter(mir, context, class)? {
        pushes.push(format!(
            "        smelt_proto_entries.push(({CONSTRUCTOR_KEY:?}.to_owned(), {adapter}));\n",
            adapter = adapter.delimited()
        ));
    }
    if pushes.is_empty() {
        return Ok(None);
    }
    // Entries are keyed under the runtime's `__smelt_method:` prefix, which
    // `smelt_get_object_field` resolves after the own property misses and which
    // key enumeration, structural equality, hashing and JSON all skip: a class's
    // methods are non-enumerable.
    let mut out = String::new();
    out.push_str(
        "    /// Prototype-carried members of this class, as receiver-bound erased functions.\n",
    );
    out.push_str("    #[allow(dead_code)]\n");
    out.push_str(&format!(
        "    fn {PROTO_ENTRIES_METHOD}(&self) -> Vec<(String, SmeltUnknown)> {{\n"
    ));
    out.push_str(
        "        let mut smelt_proto_entries: Vec<(String, SmeltUnknown)> = Vec::new();\n",
    );
    for push in pushes {
        out.push_str(&push);
    }
    out.push_str("        smelt_proto_entries\n");
    out.push_str("    }\n");
    Ok(Some(out))
}

/// Name of the generated inherent method that lists a class's own-property
/// methods (see [`class_own_methods_method`]).
pub(crate) const OWN_METHODS_METHOD: &str = smelt_stdlib::runtime_symbols::boundary::OWN_METHODS;

/// The own-property methods an instance of `class` carries, its bases' first,
/// each with the defining class.
fn own_methods_of<'mir>(
    mir: &'mir Mir,
    class: &'mir MirClass,
) -> Vec<(&'mir MirClass, smelt_hir::OwnMethod)> {
    let mut chain = vec![class];
    let mut seen = HashSet::from([class.name]);
    while let Some(base) = chain
        .last()
        .and_then(|current| current.base)
        .and_then(|base| crate::classes::find_class(mir, base))
    {
        if !seen.insert(base.name) {
            break;
        }
        chain.push(base);
    }
    chain
        .into_iter()
        .rev()
        .flat_map(|defining| defining.own_methods.iter().map(move |own| (defining, *own)))
        .collect()
}

/// Whether instances of `class` carry own-property methods.
pub(crate) fn class_has_own_methods(mir: &Mir, class: &MirClass) -> bool {
    !own_methods_of(mir, class).is_empty()
}

/// Emit the `__smelt_own_methods` inherent method for a class whose
/// instances carry own-property methods (decision F of
/// `docs/design/decisions-2026-12.md`): arrow-valued fields lowered as
/// methods, which are still own enumerable keys of every instance.
///
/// Each entry is `(anchor, key, function)`: the function bound to this
/// instance, listed before the own field `anchor` (the field that followed
/// it in declaration order), or after every field when there is none. An
/// erased view splices them in with `smelt_insert_own_methods`, so
/// `Object.keys`, a spread, `in` and `hasOwnProperty` see the field where
/// the source declared it. `None` when the class carries none.
pub(crate) fn class_own_methods_method(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Option<String>, EmitError> {
    let entries = own_method_entries(mir, context, class)?;
    if entries.is_empty() {
        return Ok(None);
    }
    let mut out = String::new();
    out.push_str("    /// Own-property methods of this instance, bound to it, with the own field each precedes.\n");
    out.push_str("    #[allow(dead_code)]\n");
    out.push_str(&format!(
        "    fn {OWN_METHODS_METHOD}(&self) -> Vec<(Option<&'static str>, String, SmeltUnknown)> {{\n"
    ));
    out.push_str("        Vec::from([\n");
    for OwnMethodEntry { anchor, key, value } in entries {
        out.push_str(&format!(
            "            ({anchor:?}, {key:?}.to_owned(), {value}),\n"
        ));
    }
    out.push_str("        ])\n    }\n");
    Ok(Some(out))
}

/// An own-property method of an instance, as its erased view lists it.
pub(crate) struct OwnMethodEntry {
    /// The own field it precedes, or `None` after every field.
    pub(crate) anchor: Option<String>,
    /// Its property name.
    pub(crate) key: String,
    /// The function bound to the instance `self`, rendered.
    pub(crate) value: String,
}

/// The own-property methods of `class` (see [`class_own_methods_method`]).
pub(crate) fn own_method_entries(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Vec<OwnMethodEntry>, EmitError> {
    let owned = own_methods_of(mir, class);
    let mut entries = Vec::new();
    // Every own field of an instance, its bases' first: the method of a base
    // declared after the base's last field precedes the next level's first.
    let effective_fields = crate::classes::effective_class_fields(mir, class);
    for (defining, own) in owned {
        let Some(function) = effective_class_methods(mir, class)
            .into_iter()
            .filter_map(|method| function_by_id(mir, method))
            .find(|function| matches!(function.origin, HirOrigin::ClassMethod { method, .. } if method == own.name))
        else {
            continue;
        };
        let key = mir
            .names
            .get(own.name)
            .or_else(|| mir.symbols.get(own.name))
            .ok_or_else(|| EmitError::new("own method references an unknown symbol"))?;
        // The field that followed it in its class; a method declared after
        // every field of its class precedes the next class's first field.
        let anchor = defining
            .fields
            .iter()
            .skip(own.position)
            .chain(
                effective_fields
                    .iter()
                    .skip_while(|field| {
                        defining
                            .fields
                            .iter()
                            .all(|own_field| own_field.name != field.name)
                    })
                    .skip_while(|field| {
                        defining
                            .fields
                            .iter()
                            .any(|own_field| own_field.name == field.name)
                    }),
            )
            .find(|field| field.visibility.is_own_property())
            .map(|field| {
                mir.names
                    .get(field.name)
                    .or_else(|| mir.symbols.get(field.name))
                    .unwrap_or("field")
            });
        let value = if method_is_proto_eligible(mir, context, class.name, function) {
            let rust_method = context
                .names()
                .method(own.name)
                .ok_or_else(|| EmitError::new("class method has no planned Rust name"))?
                .as_str()
                .to_owned();
            method_adapter(mir, context, class.name, function, &rust_method)?.into_string()
        } else {
            format!(
                "smelt_unbridged_member({member:?})",
                member = format!("{}.{key}", class_source_name(mir, class.name))
            )
        };
        entries.push(OwnMethodEntry {
            anchor: anchor.map(str::to_owned),
            key: key.to_owned(),
            value,
        });
    }
    Ok(entries)
}

/// The source spelling of the name of `class`, which differs from its Rust name
/// when several modules declare a class of that name.
pub(crate) fn class_source_name(mir: &Mir, class: smelt_hir::Symbol) -> &str {
    mir.names
        .get(class)
        .or_else(|| mir.symbols.get(class))
        .unwrap_or("class")
}

/// One entry per `#private` field, so an instance round-trips through the
/// erased carrier with its private state. Under the method prefix every
/// enumeration, equality and JSON view skips it; `value["#x"]` misses it,
/// since a member read of a `#` name does not consult the prefix.
fn hidden_field_entries(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Vec<String>, EmitError> {
    let base = if context.is_reference_class(class.name) {
        "self.0.borrow()"
    } else {
        "self"
    };
    class
        .fields
        .iter()
        .filter(|field| !field.visibility.is_own_property())
        .map(|field| {
            let source = mir
                .names
                .get(field.name)
                .or_else(|| mir.symbols.get(field.name))
                .unwrap_or("field");
            let key = format!("{METHOD_KEY_PREFIX}{source}");
            let rust_field = context.names().field(mir, field.name).into_string();
            let read = RustExpr::chain(format!("{base}.{rust_field}")).cloned_value();
            let value = record_field_unknown_expr(mir, &read, field.ty)?;
            Ok(format!(
                "        smelt_proto_entries.push(({key:?}.to_owned(), {value}));\n",
                value = value.delimited()
            ))
        })
        .collect()
}

/// Whether a class emits a `__smelt_proto_entries` method at all.
///
/// The erasure sites consult this before appending the call, so a class with no
/// eligible method keeps its previous output exactly.
pub(crate) fn class_has_proto_entries(mir: &Mir, context: &EmitContext, class: &MirClass) -> bool {
    effective_class_methods(mir, class)
        .into_iter()
        .filter_map(|method| function_by_id(mir, method))
        .any(|function| matches!(function.origin, HirOrigin::ClassMethod { .. }))
        || class
            .fields
            .iter()
            .any(|field| !field.visibility.is_own_property())
        || constructor_adapter(mir, context, class).is_ok_and(|adapter| adapter.is_some())
}

/// The Rust path a static member of `class` is called through.
///
/// A static member cannot mention the class's type parameters (TS2302), so a
/// generic class's statics are the same at every instantiation and any one
/// names them: the erased carrier, which meets every bound the generated
/// `impl` places on a class parameter. Without it `Box::of(x)` leaves the
/// class's parameter uninferable (E0283).
pub(crate) fn static_receiver_path(
    mir: &Mir,
    context: &EmitContext,
    class: smelt_hir::Symbol,
) -> Result<String, EmitError> {
    let rust_class = context.names().type_name(class)?.as_str().to_owned();
    let erased_params: Vec<String> = crate::classes::find_class(mir, class)
        .into_iter()
        .flat_map(|found| &found.type_params)
        .map(|param| {
            crate::emitter::record_absence::listed_placeholder(
                context,
                class,
                param.name,
                "SmeltUnknown",
            )
        })
        .collect();
    Ok(if erased_params.is_empty() {
        rust_class
    } else {
        format!("{rust_class}::<{}>", erased_params.join(", "))
    })
}

/// A class's static methods as `(property key, erased function)` entries of its
/// class value, and its static accessors as an instance's class value holds those of
/// the instance: one entry `__smelt_method:<property>` with the getter and the setter.
///
/// In JavaScript a static method is an own property of the class object, so
/// `Counter[key]()` and `pattern[P.matcher]()` on a class read through a
/// value find it there. A class value carried only its name and constructor,
/// so every such read missed and the call panicked. The key is the method's
/// source property name, which for a symbol-named method (`static [key]()`) is
/// the folded symbol key `smelt_property_key` computes from the runtime symbol.
///
/// The eligibility is [`method_is_proto_eligible`]'s, minus the receiver: a
/// generic class (no `Class::method` can be spelled without its arguments), a
/// generic, async or generator method, a rest parameter, or a parameter or
/// return the carrier cannot cross leaves the method out, as before.
pub(crate) fn class_static_entries(
    mir: &Mir,
    context: &EmitContext,
    class: smelt_hir::Symbol,
) -> Result<Vec<(String, RustExpr)>, EmitError> {
    if crate::classes::find_class(mir, class).is_none() {
        return Ok(Vec::new());
    }
    let rust_class = static_receiver_path(mir, context, class)?;
    let mut entries = Vec::new();
    // The class's own static methods, then each ancestor's it does not
    // redeclare: a class value answers its inherited statics too, run with
    // the class itself as `this` (`crate::static_receiver`).
    let mut chain = Vec::new();
    let mut current = Some(class);
    let mut seen_classes = HashSet::new();
    while let Some(name) = current
        && seen_classes.insert(name)
    {
        chain.push(name);
        current = crate::classes::find_class(mir, name).and_then(|chain_class| chain_class.base);
    }
    let mut seen_methods = HashSet::new();
    let ordered = chain.iter().flat_map(|owner_class| {
        mir.functions.iter().filter(move |function| {
            matches!(function.origin, HirOrigin::ClassStaticMethod { class: owner, .. } if owner == *owner_class)
        })
    });
    for function in ordered {
        let HirOrigin::ClassStaticMethod {
            class: owner,
            method,
            ..
        } = function.origin
        else {
            continue;
        };
        let method_key = mir.names.get(method).or_else(|| mir.symbols.get(method));
        if !seen_methods.insert(method_key) {
            continue;
        }
        let inherited = owner != class;
        if (inherited
            && crate::classes::find_class(mir, owner)
                .is_none_or(|owner_class| !owner_class.type_params.is_empty()))
            || !function.type_params.is_empty()
            || !return_type_is_erasable(mir, function.return_ty)
            || !function.params.iter().enumerate().all(|(index, param)| {
                local_decl(function, *param).is_some_and(|local| {
                    param_crosses_erased_call(mir, context, function, index, local.ty)
                })
            })
        {
            continue;
        }
        let source_name = mir
            .names
            .get(method)
            .or_else(|| mir.symbols.get(method))
            .ok_or_else(|| EmitError::new("static method references an unknown symbol"))?
            .to_owned();
        let rust_method = crate::emitter::static_method_rust_name(context, function.id)?;
        let receiver = context
            .static_receivers()
            .receiver_class(function.id)
            .map(|_| rust_class.clone());
        let owner_class = context.names().type_name(owner)?.as_str().to_owned();
        let adapter = erased_callable_adapter(
            mir,
            context,
            owner,
            function,
            &MethodReceiver::Static(owner_class, receiver),
            &rust_method,
        )?;
        entries.push((source_name, adapter));
    }
    Ok(joined_accessors(entries))
}

/// The names `class` owns as JavaScript lists them: those of the class value, its static
/// methods and accessors before its static fields, and those of its prototype.
pub(crate) fn class_own_names<'mir>(
    mir: &'mir Mir,
    class: &MirClass,
) -> (Vec<&'mir str>, Vec<&'mir str>) {
    let text = |name| mir.names.get(name).or_else(|| mir.symbols.get(name));
    let mut own = vec!["length", "name", "prototype"];
    let mut prototype = vec!["constructor"];
    let add = |names: &mut Vec<&'mir str>, name: Option<&'mir str>| {
        // A private member is no property.
        names.extend(name.filter(|new| !new.starts_with('#') && !names.contains(new)));
    };
    let member = |symbol| text(symbol).map(|name| accessor_property(name).unwrap_or(name));
    // How a class reaches a static it inherits is no member of its own.
    let reaches_inherited = |function: FuncId| {
        class.static_fields.iter().any(|field| {
            field
                .inherited
                .is_some_and(|access| [access.getter, access.setter].contains(&function))
        })
    };
    for function in &mir.functions {
        match function.origin {
            HirOrigin::ClassStaticMethod {
                class: owner,
                method,
                ..
            } if owner == class.name && !reaches_inherited(function.id) => {
                add(&mut own, member(method));
            }
            // An arrow function in a field is the instance's own.
            HirOrigin::ClassMethod {
                class: owner,
                method,
                ..
            } if owner == class.name
                && !class.own_methods.iter().any(|held| held.name == method) =>
            {
                add(&mut prototype, member(method));
            }
            HirOrigin::Body(_)
            | HirOrigin::ClassConstructor { .. }
            | HirOrigin::ClassMethod { .. }
            | HirOrigin::ClassStaticMethod { .. } => {}
        }
    }
    for field in &class.static_fields {
        if field.inherited.is_none() && !matches!(field.visibility, smelt_hir::Visibility::Hidden) {
            add(&mut own, text(field.name));
        }
    }
    // A name that is an index comes first, in order.
    for names in [&mut own, &mut prototype] {
        names.sort_by_key(|name| crate::json_typed::array_index_key(name).unwrap_or(u32::MAX));
    }
    (own, prototype)
}

/// The property whose getter or setter the method `name` is.
pub(crate) fn accessor_property(name: &str) -> Option<&str> {
    name.strip_prefix(GETTER_PREFIX)
        .or_else(|| name.strip_prefix(SETTER_PREFIX))
}

/// `entries` with the getter and the setter of each property as one accessor entry, in
/// the place of the first of the two.
fn joined_accessors(entries: Vec<(String, RustExpr)>) -> Vec<(String, RustExpr)> {
    let half = |name: &str| {
        [
            (GETTER_PREFIX, "__smelt_get"),
            (SETTER_PREFIX, "__smelt_setter"),
        ]
        .into_iter()
        .find_map(|(prefix, marker)| Some((name.strip_prefix(prefix)?.to_owned(), marker)))
    };
    let mut joined = Vec::new();
    let mut accessors: Vec<(String, usize, Vec<String>)> = Vec::new();
    for (name, adapter) in entries {
        let Some((property, marker)) = half(&name) else {
            joined.push((name, adapter));
            continue;
        };
        let written = format!("({marker:?}.to_owned(), {})", adapter.delimited());
        if let Some((.., halves)) = accessors.iter_mut().find(|(held, ..)| *held == property) {
            halves.push(written);
        } else {
            accessors.push((property.clone(), joined.len(), vec![written]));
            joined.push((format!("{METHOD_KEY_PREFIX}{property}"), adapter));
        }
    }
    for (_, position, halves) in accessors {
        if let Some((_, value)) = joined.get_mut(position) {
            *value = RustExpr::chain(format!(
                "SmeltUnknown::Object(SmeltObject::new(Vec::from([{}])))",
                halves.join(", ")
            ));
        }
    }
    joined
}

/// Look up a MIR function by id.
fn function_by_id(mir: &Mir, id: FuncId) -> Option<&MirFunction> {
    mir.functions.get(usize::try_from(id.0).ok()?)
}

/// Look up a local declaration in a function by id.
fn local_decl(function: &MirFunction, local: LocalId) -> Option<&smelt_mir::LocalDecl> {
    function.locals.get(usize::try_from(local.0).ok()?)
}
