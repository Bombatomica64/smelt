//! Helpers for emitting Rust class storage, generics, and inheritance surfaces.
#![expect(
    clippy::redundant_pub_crate,
    reason = "class helpers are shared across sibling emitter modules"
)]

use crate::rust::RustExpr;
use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    Callee, FuncId, LocalDecl, LocalId, Mir, MirClass, MirField, MirFunction, MirInterface,
    Operand, Place, Statement, Terminator,
};

use crate::emitter::record_absence::{bounded_param, listed_param, listed_placeholder};
use crate::map_key_params::{
    class_type_param_used_as_map_key, interface_type_param_used_as_map_key,
};
use crate::{EmitError, emitter::EmitContext, generic_bindings};

/// The trait bounds every generated type parameter carries in a program with
/// the erased carrier.
///
/// ONE set, spelled once. A generated type parameter is reached through the
/// crate's own erasure round trip (`IntoSmeltUnknown` / `SmeltFromUnknown`), is
/// stored in `Rc`-shared cells (`Clone`, `'static`) and is materialized by
/// `Default::default()` in every generated `Default` body — so every generic
/// item the crate emits needs the same set, and a per-item subset is a bug
/// waiting on the first field whose type is another generated class.
///
/// Bounds that belong to ONE parameter's use rather than to all of them are
/// appended by the caller, not added here: `SmeltKey` for a parameter used
/// as a map key (see [`map_key_bounds`]) and the generated
/// `F{n}: Fn(..) + ?Sized` callback bounds are both of that kind.
pub(crate) const GENERATED_TYPE_PARAM_BOUNDS: &str =
    "Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static";

/// The same set in a program without the erased carrier: the erasure traits
/// do not exist there, and no body converts a value to or from the carrier
/// (`gates::assert_no_carrier` checks the emitted text).
const CARRIER_FREE_TYPE_PARAM_BOUNDS: &str = "Clone + Default + 'static";

/// [`GENERATED_TYPE_PARAM_BOUNDS`] in a program where a generic body stores a
/// value of its type parameter in a Python slot of no static type
/// (`runtime_demand::Need::PyTypedParams`).
const PY_TYPED_PARAM_BOUNDS: &str =
    "Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + SmeltPyTyped + 'static";

/// [`PY_TYPED_PARAM_BOUNDS`] in a program without the erased carrier.
const CARRIER_FREE_PY_TYPED_PARAM_BOUNDS: &str = "Clone + Default + SmeltPyTyped + 'static";

/// [`CARRIER_FREE_TYPE_PARAM_BOUNDS`] in a program where a generic body writes a value
/// of its type parameter (`runtime_demand::Need::PyTextParams`).
const PY_TEXT_PARAM_BOUNDS: &str = "Clone + Default + SmeltPyRepr + 'static";

/// The same where one compares two of them (`runtime_demand::Need::PyEqualParams`).
const PY_EQUAL_PARAM_BOUNDS: &str = "Clone + Default + PartialEq + 'static";

/// The same where the generic bodies do both.
const PY_TEXT_AND_EQUAL_PARAM_BOUNDS: &str = "Clone + Default + PartialEq + SmeltPyRepr + 'static";

/// The bounds every generated type parameter of the program `demand` describes
/// carries: [`GENERATED_TYPE_PARAM_BOUNDS`] with the carrier, else
/// [`CARRIER_FREE_TYPE_PARAM_BOUNDS`].
pub(crate) const fn generated_type_param_bounds(
    demand: &crate::runtime_demand::RuntimeDemand,
) -> &'static str {
    use crate::runtime_demand::Need;
    match (
        demand.has(Need::PyTextParams),
        demand.has(Need::PyEqualParams),
    ) {
        (true, true) => return PY_TEXT_AND_EQUAL_PARAM_BOUNDS,
        (true, false) => return PY_TEXT_PARAM_BOUNDS,
        (false, true) => return PY_EQUAL_PARAM_BOUNDS,
        (false, false) => {}
    }
    match (demand.has(Need::Unknown), demand.has(Need::PyTypedParams)) {
        (true, false) => GENERATED_TYPE_PARAM_BOUNDS,
        (false, false) => CARRIER_FREE_TYPE_PARAM_BOUNDS,
        (true, true) => PY_TYPED_PARAM_BOUNDS,
        (false, true) => CARRIER_FREE_PY_TYPED_PARAM_BOUNDS,
    }
}

/// Return the Rust storage type name of a MIR class, from the crate's name
/// plan (see [`crate::names`]).
pub(crate) fn class_name_text(
    context: &EmitContext,
    class: &MirClass,
) -> Result<String, EmitError> {
    Ok(context.names().type_name(class.name)?.as_str().to_owned())
}

/// The bounds of the type parameter `param` in the `impl`s of the class or
/// record `owner`: the generated set, after the trait of its declared bound.
fn class_param_bounds(context: &EmitContext, owner: Symbol, param: Symbol) -> String {
    let generated = generated_type_param_bounds(context.demand());
    context
        .bound_traits
        .class_param_trait(owner, param)
        .map_or_else(
            || generated.to_owned(),
            |planned| format!("{} + {generated}", planned.trait_name),
        )
}

/// Render the generic parameter declaration suffix for a class, such as `<T>`.
///
/// The returned text is empty for non-generic classes so callers can append it
/// directly after a struct, trait, or impl target name without extra branching.
pub(crate) fn class_type_params_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<String, EmitError> {
    let params = listed_params(mir, context, class.name, &class.type_params, "class")?;
    Ok(carried_generics_text(context, class.name, params))
}

/// Pair every declared type parameter with its Rust identifier, in
/// declaration order.
///
/// `owner_kind` names the declaring item (`class`, `interface`) in the error a
/// parameter with no interned name produces.
pub(crate) fn type_param_idents(
    mir: &Mir,
    type_params: &[smelt_hir::TypeParamDef],
    owner_kind: &str,
) -> Result<Vec<(Symbol, String)>, EmitError> {
    type_params
        .iter()
        .map(|param| {
            mir.symbols
                .get(param.name)
                .map(|name| (param.name, crate::names::type_param(name).into_string()))
                .ok_or_else(|| {
                    EmitError::new(format!("{owner_kind} type parameter has unknown symbol"))
                })
        })
        .collect()
}

/// The declared type parameters of `owner` as its struct lists them: each
/// identifier, with the policy of its absent values when it has one.
fn listed_params(
    mir: &Mir,
    context: &EmitContext,
    owner: Symbol,
    type_params: &[smelt_hir::TypeParamDef],
    owner_kind: &str,
) -> Result<Vec<String>, EmitError> {
    type_param_idents(mir, type_params, owner_kind)?
        .into_iter()
        .map(|(name, ident)| listed_param(mir, context, owner, name, ident))
        .collect()
}

/// Wrap the rendered parameters `owner`'s emitted Rust still carries in `<..>`.
///
/// `params` holds one entry per declared type parameter, in declaration order.
/// The positions [`crate::generic_elision`] drops for `owner` are removed
/// first, so the declaration and every reference agree on arity. The result is
/// empty when no parameter is left, so a caller can append it directly after a
/// struct, trait, or impl target name.
fn carried_generics_text(context: &EmitContext, owner: Symbol, params: Vec<String>) -> String {
    let params = context.type_param_elision().retain_carried(owner, params);
    if params.is_empty() {
        return String::new();
    }
    format!("<{}>", params.join(", "))
}

/// Render the generic parameter declaration suffix for an interface.
///
/// Interface type parameters must survive into Rust storage types because
/// function signatures can refer to instantiated interface names such as
/// `ContextOptions<SmeltUnknown>`. The returned suffix mirrors class generic
/// emission and is empty for non-generic interfaces.
pub(crate) fn interface_type_params_text(
    mir: &Mir,
    context: &EmitContext,
    interface: &MirInterface,
) -> Result<String, EmitError> {
    let params = listed_params(
        mir,
        context,
        interface.name,
        &interface.type_params,
        "interface",
    )?;
    Ok(carried_generics_text(context, interface.name, params))
}

/// Render bounded generic parameters for interface impl blocks.
pub(crate) fn interface_impl_generics_text(
    mir: &Mir,
    context: &EmitContext,
    interface: &MirInterface,
) -> Result<String, EmitError> {
    let params = type_param_idents(mir, &interface.type_params, "interface")?
        .into_iter()
        .map(|(name, ident)| {
            // The same field-driven key bound a class carries
            // (`map_key_bounds`): an object-shaped record with
            // a `Record<P, V>` field stores a `SmeltJsMap<P, V>`.
            let mut bound = generated_type_param_bounds(context.demand()).to_owned();
            let keys_a_map = interface_type_param_used_as_map_key(mir, interface, name);
            if let Some(key_bounds) = map_key_bounds(context, keys_a_map, name) {
                bound.push_str(" + ");
                bound.push_str(key_bounds);
            }
            let listed = listed_param(mir, context, interface.name, name, ident)?;
            Ok(bounded_param(&listed, &bound))
        })
        .collect::<Result<Vec<_>, EmitError>>()?;
    Ok(carried_generics_text(context, interface.name, params))
}

/// The bounds of a type parameter that is a type argument of the record `owner`, in a
/// function that shows one at other arguments.
pub(crate) fn view_param_bounds(mir: &Mir, context: &EmitContext, owner: Symbol) -> String {
    let mut bounds = vec![generated_type_param_bounds(context.demand())];
    if let Some(interface) = mir.interface_named(owner) {
        for param in &interface.type_params {
            let keys_a_map = interface_type_param_used_as_map_key(mir, interface, param.name);
            bounds.extend(
                map_key_bounds(context, keys_a_map, param.name)
                    .filter(|bound| !bounds.contains(bound)),
            );
        }
    }
    bounds.join(" + ")
}

/// Render the generic argument suffix for a class, such as `<T>`.
///
/// This mirrors [`class_type_params_text`] for places where the generated Rust
/// references an already-declared class type rather than declaring parameters.
pub(crate) fn class_type_args_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<String, EmitError> {
    class_type_params_text(mir, context, class)
}

/// The bounds a type parameter `name` needs to key a map (`Dict`), or `None`
/// when it keys none; `keys_a_map` says whether its declaration keys one by it
/// ([`crate::map_key_params`]).
///
/// A `SmeltJsMap<K, V>`'s methods (`get`, `insert`, `contains_key`, `remove`,
/// `len`, `clear`) require `K: SmeltKey + Clone` because keys are compared
/// through the erased JS key-equality projection. The impl block that calls
/// those methods must carry the `SmeltKey` bound on `K` or the generated
/// code fails to type-check (`E0599`/`E0277` "trait bounds were not
/// satisfied"). One that stands only for record keys has the bounds of those
/// instead ([`crate::record_keys`]).
fn map_key_bounds(context: &EmitContext, keys_a_map: bool, name: Symbol) -> Option<&'static str> {
    if context.record_keys().contains(name) {
        return Some(context.record_keys().bounds());
    }
    keys_a_map.then_some("SmeltKey")
}

/// Whether the type parameter `name` of `class` keys a map compared by
/// `SmeltKey`.
pub(crate) fn keys_js_map(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    name: Symbol,
) -> bool {
    !context.record_keys().contains(name) && class_type_param_used_as_map_key(mir, class, name)
}

/// The class declared under `name`.
pub(crate) fn find_class(mir: &Mir, name: Symbol) -> Option<&MirClass> {
    mir.class_named(name)
}

/// Whether an instance of the class `name` has the member `member`, by its source name:
/// a field, a method or an accessor of the class or of one it extends.
pub(crate) fn has_member(mir: &Mir, name: Symbol, member: &str) -> bool {
    let named =
        |symbol: Symbol| mir.names.get(symbol).or_else(|| mir.symbols.get(symbol)) == Some(member);
    let own = |class: &MirClass| {
        class.fields.iter().any(|field| named(field.name))
            || class
                .descriptors
                .iter()
                .any(|accessor| !accessor.is_static && named(accessor.name))
            || class.methods.iter().any(|id| {
                mir.function(*id).is_some_and(|function| {
                    matches!(function.origin, smelt_mir::HirOrigin::ClassMethod { method, .. } if named(method))
                })
            })
    };
    let classes = mir.class_mro(name).into_iter();
    classes.filter_map(|class| find_class(mir, class)).any(own)
}

/// The subclasses of the class `name` whose instances have the member `member`, when
/// its own do not.
pub(crate) fn subclasses_with(mir: &Mir, name: Symbol, member: &str) -> Vec<Symbol> {
    if has_member(mir, name, member) {
        return Vec::new();
    }
    let mut below = crate::structural_views::Subclasses::of(mir).descendants(name);
    below.retain(|class| has_member(mir, *class, member));
    below
}

/// Render the generic parameters of the hand-written `Default` impl of the
/// class or record `owner`, which declares `type_params`.
///
/// It is used together with a field-type `where` clause, never instead of it.
/// The clause alone is not enough: a field default can require a bound through
/// an expression the field's TYPE does not mention, as a promise field
/// defaulting to `SmeltFuture::resolved(SmeltUnion9::M0(Default::default()))`
/// does when the union renders without its argument. A parameter that keys a
/// record needs its bounds here too, to make the empty record.
pub(crate) fn default_impl_generics_text(
    mir: &Mir,
    context: &EmitContext,
    owner: Symbol,
    type_params: impl Iterator<Item = Symbol>,
) -> Result<String, EmitError> {
    let params = type_params
        .map(|name| {
            let bounds = class_param_bounds(context, owner, name);
            let ident = mir
                .symbols
                .get(name)
                .map(crate::names::type_param)
                .ok_or_else(|| EmitError::new("type parameter has unknown symbol"))?;
            let listed = listed_param(mir, context, owner, name, ident.into_string())?;
            Ok(if context.record_keys().contains(name) {
                bounded_param(
                    &listed,
                    &format!("{bounds} + {}", context.record_keys().bounds()),
                )
            } else {
                bounded_param(&listed, &bounds)
            })
        })
        .collect::<Result<Vec<_>, EmitError>>()?;
    Ok(carried_generics_text(context, owner, params))
}

/// Render the generic parameter suffix used on inherent impl blocks.
///
/// The helper is intentionally separate from struct rendering because impl
/// blocks are the first place bounds may be introduced as class codegen grows.
/// A type parameter used as a map key in any field additionally gains the
/// `SmeltKey` bound the map methods require (see
/// [`map_key_bounds`]).
pub(crate) fn class_impl_generics_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<String, EmitError> {
    let params = type_param_idents(mir, &class.type_params, "class")?
        .into_iter()
        .map(|(name, ident)| {
            let mut bound = class_param_bounds(context, class.name, name);
            let keys_a_map = class_type_param_used_as_map_key(mir, class, name);
            if let Some(key_bounds) = map_key_bounds(context, keys_a_map, name) {
                bound.push_str(" + ");
                bound.push_str(key_bounds);
            }
            let listed = listed_param(mir, context, class.name, name, ident)?;
            Ok(bounded_param(&listed, &bound))
        })
        .collect::<Result<Vec<_>, EmitError>>()?;
    Ok(carried_generics_text(context, class.name, params))
}

/// How [`type_holds_function`] treats a class or interface type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NominalStorage {
    /// A class or interface is its own Rust type with its own `Clone`, `Debug`
    /// and `Default` impls, so naming one does not make a struct field "hold a
    /// function". This is the question a derive or clone decision asks: does
    /// THIS spelling store an `Rc<dyn Fn..>` that a derive cannot see through?
    Opaque,
    /// A class or interface is storage like any container: its struct owns its
    /// type arguments and its effective (inherited and own) fields, and every
    /// function-typed field is an owned `'static` handle that no borrowed
    /// `&dyn Fn` can be placed into. This is the question callback-escape
    /// analysis asks. A callable-object interface makes it load-bearing: its
    /// synthetic `__smelt_call` slot IS a function field, and stopping at the
    /// class left a captured callback parameter borrowed, which then failed
    /// borrowck ("`'1` must outlive `'static`", es-toolkit `curry`). Reading only
    /// a class's own fields missed an inherited callback field the same way.
    Followed,
}

/// Return whether a value of type `ty` holds a function value: a function
/// itself, or a list, set, dict, `Map`, optional, future, tuple or union that
/// holds one, and, under [`NominalStorage::Followed`], a class or interface
/// whose storage holds one.
///
/// The one function-storage walk in codegen. Three copies once existed; they
/// differed in whether they followed classes (correct per caller, hence the
/// explicit policy) but also in details that were not policy: the class hop
/// read a class's own fields instead of [`effective_class_fields`], so a
/// subclass inheriting a callback field did not retain it, and one copy walked
/// into generators while the other two did not. A generator is an opaque
/// handle under both policies: `SmeltGenerator` is `Clone` and `Debug` for any
/// element type.
pub(crate) fn type_holds_function(mir: &Mir, ty: TypeId, nominal: NominalStorage) -> bool {
    let is_function = |found: &Type| matches!(found, Type::Function(_));
    type_holds_seen(mir, ty, nominal, &is_function, &mut HashSet::new())
}

/// Whether a value of type `ty` holds one of a type `is_wanted` accepts, by the
/// walk of [`type_holds_function`].
pub(crate) fn type_holds(
    mir: &Mir,
    ty: TypeId,
    nominal: NominalStorage,
    is_wanted: &dyn Fn(&Type) -> bool,
) -> bool {
    type_holds_seen(mir, ty, nominal, is_wanted, &mut HashSet::new())
}

/// Whether a value of type `ty` holds a value of the class `is_wanted` names,
/// by the walk of [`type_holds_function`] that follows classes.
pub(crate) fn type_holds_class(mir: &Mir, ty: TypeId, is_wanted: impl Fn(Symbol) -> bool) -> bool {
    let is_class = |found: &Type| matches!(found, Type::Class { name, .. } if is_wanted(*name));
    type_holds_seen(
        mir,
        ty,
        NominalStorage::Followed,
        &is_class,
        &mut HashSet::new(),
    )
}

/// The storage walk, with the cycle guard the class hop needs: a class
/// may name itself through a field (`interface Node { next: Node }`), and the
/// type graph is otherwise acyclic.
fn type_holds_seen(
    mir: &Mir,
    ty: TypeId,
    nominal: NominalStorage,
    is_wanted: &dyn Fn(&Type) -> bool,
    seen: &mut HashSet<TypeId>,
) -> bool {
    if !seen.insert(ty) {
        return false;
    }
    let mut holds = |inner: TypeId| type_holds_seen(mir, inner, nominal, is_wanted, seen);
    match mir.types.get(ty) {
        Some(found) if is_wanted(found) => true,
        Some(Type::Function(_)) => false,
        // `Type::Class` names either a class or an interface: both emit a Rust
        // struct that owns its fields.
        Some(Type::Class { name, args }) if nominal == NominalStorage::Followed => {
            if args.iter().any(|arg| holds(*arg)) {
                return true;
            }
            let fields = find_class(mir, *name)
                .map(|class| effective_class_fields(mir, class))
                .or_else(|| {
                    mir.interfaces
                        .iter()
                        .find(|interface| interface.name == *name)
                        .map(|interface| effective_interface_fields(mir, interface))
                })
                .unwrap_or_default();
            fields.iter().any(|field| holds(field.ty))
        }
        // A generator owns its state behind the runtime type, not as a field.
        Some(Type::Class { .. } | Type::Generator { .. } | Type::GeneratorResult { .. }) | None => {
            false
        }
        Some(other) => other.children().any(holds),
    }
}

/// Return the flattened field layout for a class.
///
/// Smelt stores subclass values with inherited fields first and own fields
/// after them. This helper follows the single-inheritance chain. When a
/// subclass redeclares a field from its base class, the subclass field
/// replaces the inherited slot so Rust struct storage stays valid and matches
/// the effective source member surface.
///
/// An inherited field's type is spelled in its declaring base's scope, so it
/// is rewritten into `class`'s scope through each level's `base_args`:
/// `class YearParser extends Parser<number>` stores `Parser`'s `parse:
/// (input) => ParseResult<T>` slot as `ParseResult<f64>`, not with a `T` the
/// subclass does not declare. The substituted types are interned by MIR's
/// `generic_records` pass; a layer missing from the table keeps its declared
/// type.
pub(crate) fn effective_class_fields(mir: &Mir, class: &MirClass) -> Vec<MirField> {
    // The chain root first, so a base's fields lead and an override replaces
    // the inherited slot in place. The slot lookup is a map: a linear `find`
    // per field made a long `extends` chain cubic overall (measured by
    // `tests/compile_scaling.rs`).
    let mut chain = vec![class];
    let mut seen = HashSet::from([class.name]);
    while let Some(base) = chain.last().and_then(|last| base_class(mir, last)) {
        if !seen.insert(base.name) {
            break;
        }
        chain.push(base);
    }
    // Several bases: the fields of every class of the MRO, by name (a
    // multiple-inheritance class and its bases are never generic, so no
    // level substitutes a type).
    let level_substitutions = if mir.in_multiple_inheritance_hierarchy(class.name) {
        chain = mir
            .class_mro(class.name)
            .into_iter()
            .filter_map(|name| find_class(mir, name))
            .collect();
        vec![HashMap::new(); chain.len()]
    } else {
        chain_type_substitutions(mir, &chain)
    };
    let mut fields: Vec<MirField> = Vec::new();
    let mut slots: HashMap<Symbol, usize> = HashMap::new();
    // A subclass statics frame reaches each static it inherits through its
    // own accessor, which delegates to the base frame it links to
    // (`inherited_static_slots`), so it stores no copy of those fields: a
    // copy would be state nothing reads.
    let redirected: HashSet<Symbol> = if class.statics_of.is_some() {
        class
            .descriptors
            .iter()
            .map(|descriptor| descriptor.name)
            .collect()
    } else {
        HashSet::new()
    };
    let answers_name = accessor_answers_error_name(mir, &chain);
    for (owner, substitutions) in chain.iter().zip(&level_substitutions).rev() {
        for declared in &owner.fields {
            if answers_name && mir.symbols.get(declared.name) == Some("name") {
                continue;
            }
            if owner.name != class.name && redirected.contains(&declared.name) {
                continue;
            }
            let mut field = declared.clone();
            field.ty = generic_bindings::substitute_existing_type(mir, declared.ty, substitutions);
            if let Some(existing) = slots
                .get(&field.name)
                .and_then(|slot| fields.get_mut(*slot))
            {
                *existing = field;
            } else {
                slots.insert(field.name, fields.len());
                fields.push(field);
            }
        }
    }
    // TypeScript declaration merging: `interface Shape { kind: string }` beside
    // `class Shape { .. }` adds `kind` to every Shape instance. Both are one
    // symbol and one generated struct (see `names::type_claim_order`, where the
    // class owns it), so the interface's members the class does not declare
    // are fields of that struct, defaulted by the constructor like any field
    // the constructor leaves unassigned. A member the class implements as a
    // method stays a method.
    if let Some(merged) = mir.interface_named(class.name) {
        let methods = class_method_names(mir, class);
        for field in &merged.fields {
            if !slots.contains_key(&field.name) && !methods.contains(&field.name) {
                slots.insert(field.name, fields.len());
                fields.push(field.clone());
            }
        }
    }
    fields
}

/// Whether an accessor of a class in `chain`, the instance's own first, answers the
/// `name` of its errors. The slot for a `name` of their own is no property then.
fn accessor_answers_error_name(mir: &Mir, chain: &[&MirClass]) -> bool {
    let is_name = |name| mir.symbols.get(name) == Some("name");
    let Some(root) = chain.last().filter(|root| root.base.is_some()) else {
        return false;
    };
    let declaring = chain.iter().find(|class| {
        (class.descriptors.iter()).any(|own| !own.is_static && is_name(own.name))
            || (class.name != root.name && class.fields.iter().any(|own| is_name(own.name)))
    });
    declaring.is_some_and(|class| (class.descriptors.iter()).any(|own| is_name(own.name)))
}

/// Moves `name` among the `fields` of an error class to where JavaScript lists
/// it: a property's place is that of its first definition.
///
/// The layout leads with the slot, because `Error.prototype` answers `name`
/// before any class writes one. The instance owns the property only from the
/// first class, base first, that declares it as a field (after the fields
/// before it) or whose constructor assigns it (after all of that class's
/// fields, which are defined before the body runs). One assigned from outside
/// comes last.
pub(crate) fn place_error_name(mir: &Mir, class: &MirClass, fields: &mut Vec<MirField>) {
    let is_name = |field: &MirField| mir.symbols.get(field.name) == Some("name");
    let mut chain = vec![class];
    while let Some(base) = chain.last().and_then(|last| base_class(mir, last)) {
        if chain.iter().any(|seen| seen.name == base.name) {
            break;
        }
        chain.push(base);
    }
    let mut before: HashSet<Symbol> = HashSet::new();
    for (level, owner) in chain.iter().rev().enumerate() {
        let declared = owner.fields.iter().position(is_name);
        // The topmost class holds the inherited slot in front of its fields;
        // elsewhere, and further back, `name` is a field the source declares.
        let inherited = level == 0 && declared == Some(0);
        let end = declared
            .filter(|_| !inherited)
            .unwrap_or(owner.fields.len());
        before.extend(owner.fields.iter().take(end).map(|field| field.name));
        // The topmost constructor starts with the built-in base's own name.
        if end < owner.fields.len() || constructor_name_writes(mir, owner) > usize::from(level == 0)
        {
            break;
        }
    }
    let Some(from) = fields.iter().position(is_name) else {
        return;
    };
    let name = fields.remove(from);
    let to = fields
        .iter()
        .rposition(|field| before.contains(&field.name))
        .map_or(0, |last| last.saturating_add(1));
    fields.insert(to, name);
}

/// How many statements of `class`'s constructor assign the instance's `name`.
fn constructor_name_writes(mir: &Mir, class: &MirClass) -> usize {
    let Some(constructor) = class
        .constructor
        .and_then(|id| mir.functions.get(usize::try_from(id.0).ok()?))
    else {
        return 0;
    };
    constructor
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter(|statement| {
            matches!(statement, Statement::AssignPlace { place: Place::Field { base, field }, .. }
                if mir.symbols.get(*field) == Some("name")
                    && usize::try_from(base.0)
                        .ok()
                        .and_then(|local| constructor.locals.get(local))
                        .is_some_and(|local| local.ty == constructor.return_ty))
        })
        .count()
}

/// A class's flattened layout -- its fields ([`effective_class_fields`]) and
/// methods ([`effective_class_methods`]) indexed by name -- computed once per
/// class by [`ClassLayouts`].
///
/// Emission asks for the layout of a field's class on every field access,
/// write and record adapter, and for the receiver's methods on every method
/// call (is it a `super` call?). Re-deriving them each time walks the
/// inheritance chain and clones every inherited member, so a long `extends`
/// chain (whose flattened output is already O(n^2)) cost a further O(n) per
/// access and O(n^2) per call (#571, `tests/compile_scaling.rs`).
#[derive(Debug)]
pub(crate) struct ClassLayout {
    /// [`effective_class_fields`] of the class, in storage order.
    fields: Vec<MirField>,
    /// Position of each field in `fields`, by name.
    slots: HashMap<Symbol, usize>,
    /// The method each source method name resolves to on the class
    /// ([`effective_class_methods`], which keeps one method per name).
    methods: HashMap<Symbol, FuncId>,
}

impl ClassLayout {
    /// Derive the layout of `class`.
    fn of(mir: &Mir, class: &MirClass) -> Self {
        let fields = effective_class_fields(mir, class);
        let slots = fields
            .iter()
            .enumerate()
            .map(|(slot, field)| (field.name, slot))
            .collect();
        let methods = effective_class_methods(mir, class)
            .into_iter()
            .filter_map(|method| {
                let function = mir.functions.get(usize::try_from(method.0).ok()?)?;
                Some((class_method_name(function)?, method))
            })
            .collect();
        Self {
            fields,
            slots,
            methods,
        }
    }

    /// The fields, in storage order.
    pub(crate) fn fields(&self) -> &[MirField] {
        &self.fields
    }

    /// The field named `name`.
    pub(crate) fn field(&self, name: Symbol) -> Option<&MirField> {
        self.fields.get(*self.slots.get(&name)?)
    }

    /// The method the source method name `name` resolves to on the class.
    fn method(&self, name: Symbol) -> Option<FuncId> {
        self.methods.get(&name).copied()
    }
}

/// Memo of each class's [`ClassLayout`], keyed by class name; one per emitted
/// crate (`EmitContext`), whose MIR no longer changes.
#[derive(Debug, Default)]
pub(crate) struct ClassLayouts {
    /// The layouts derived so far.
    memo: std::cell::RefCell<HashMap<Symbol, std::rc::Rc<ClassLayout>>>,
}

impl ClassLayouts {
    /// The layout of `class`, derived on first ask.
    pub(crate) fn of(&self, mir: &Mir, class: &MirClass) -> std::rc::Rc<ClassLayout> {
        if let Some(layout) = self.memo.borrow().get(&class.name) {
            return std::rc::Rc::clone(layout);
        }
        let layout = std::rc::Rc::new(ClassLayout::of(mir, class));
        self.memo
            .borrow_mut()
            .insert(class.name, std::rc::Rc::clone(&layout));
        layout
    }
}

/// A per-crate memo of a pure function of the MIR keyed by a class and one
/// of its member names (which descriptor a field resolves to, which nested
/// level stores it): emission asks on every member access, and the answer
/// walks the class's whole base chain.
#[derive(Debug)]
pub(crate) struct ClassMemberMemo<V: Copy> {
    /// The answers so far, by (class, member).
    memo: std::cell::RefCell<HashMap<(Symbol, Symbol), V>>,
}

impl<V: Copy> Default for ClassMemberMemo<V> {
    fn default() -> Self {
        Self {
            memo: std::cell::RefCell::default(),
        }
    }
}

impl<V: Copy> ClassMemberMemo<V> {
    /// The answer for `member` of `class`, from `compute` on first ask.
    ///
    /// `compute` may ask this memo about other classes (a base level); no
    /// borrow is held while it runs.
    pub(crate) fn get_or(&self, class: Symbol, member: Symbol, compute: impl FnOnce() -> V) -> V {
        if let Some(found) = self.memo.borrow().get(&(class, member)) {
            return *found;
        }
        let found = compute();
        self.memo.borrow_mut().insert((class, member), found);
        found
    }
}

/// The method names `class` answers, its own and inherited.
pub(crate) fn class_method_names(mir: &Mir, class: &MirClass) -> HashSet<Symbol> {
    effective_class_methods(mir, class)
        .into_iter()
        .filter_map(|method| mir.functions.get(usize::try_from(method.0).ok()?))
        .filter_map(class_method_name)
        .collect()
}

/// The source method name of a class method, `None` for any other origin.
pub(crate) const fn class_method_name(function: &MirFunction) -> Option<Symbol> {
    if let smelt_mir::HirOrigin::ClassMethod { method, .. } = function.origin {
        Some(method)
    } else {
        None
    }
}

/// Map each class in an inheritance `chain` (`chain[0]` the receiving class,
/// then its base, its base's base ..) from its type parameters to their
/// arguments in `chain[0]`'s scope; `chain[0]`'s own map is empty.
///
/// Level `k`'s `base_args` are spelled in level `k`'s scope, so they are
/// substituted through level `k`'s map before naming level `k + 1`'s
/// parameters: `C<U> extends B<U[]>`, `B<T> extends A<T>` maps `A`'s `T` to
/// `U[]`.
fn chain_type_substitutions(mir: &Mir, chain: &[&MirClass]) -> Vec<HashMap<Symbol, TypeId>> {
    let mut levels: Vec<HashMap<Symbol, TypeId>> = vec![HashMap::new()];
    for pair in chain.windows(2) {
        let [derived, base] = pair else { continue };
        let outer = levels.last().cloned().unwrap_or_default();
        let map = base
            .type_params
            .iter()
            .zip(&derived.base_args)
            .map(|(param, arg)| {
                (
                    param.name,
                    generic_bindings::substitute_existing_type(mir, *arg, &outer),
                )
            })
            .collect();
        levels.push(map);
    }
    levels
}

/// The type at which a generic base of `owner` declares the property `field` that
/// `owner` inherits, with the arguments of that base's type parameters in
/// `owner`'s scope. `None` for a property no generic base declares.
///
/// `storing` is the base whose record holds the property when a nested layout
/// decided it (`FunctionEmitter::nested_slot_level`): a method that `owner`
/// overrides is one of its own fields too, but its slot is the base's.
pub(crate) fn inherited_generic_slot(
    mir: &Mir,
    owner: Symbol,
    storing: Option<Symbol>,
    field: Symbol,
) -> Option<(TypeId, HashMap<Symbol, TypeId>)> {
    let declared_by = |name: Symbol| {
        let class = find_class(mir, name)?;
        let slot = class.fields.iter().find(|own| own.name == field)?;
        Some((name, slot.ty))
    };
    let (declaring, slot) = storing
        .and_then(declared_by)
        .or_else(|| mir.class_mro(owner).into_iter().find_map(declared_by))?;
    let arguments = inherited_type_substitution(mir, owner, declaring);
    (declaring != owner && !arguments.is_empty()).then_some((slot, arguments))
}

/// The type parameters of `declaring`, mapped to their arguments in `owner`'s
/// scope, when `owner` (transitively) extends `declaring`.
///
/// This is what an inherited method copied into `owner`'s `impl` renders its
/// declaring class's parameters as (see
/// `FunctionEmitter::inherited_copy`); [`effective_class_fields`] applies
/// the same map to the inherited fields, so the copy and the layout agree.
pub(crate) fn inherited_type_substitution(
    mir: &Mir,
    owner: Symbol,
    declaring: Symbol,
) -> HashMap<Symbol, TypeId> {
    // Only `declaring`'s own parameters are substituted: a declaring class
    // with none (or no class at all) maps nothing, whatever the chain, and
    // answering that without walking the chain keeps a long non-generic
    // `extends` chain linear (#571).
    if find_class(mir, declaring).is_none_or(|found| found.type_params.is_empty()) {
        return HashMap::new();
    }
    let Some(owner_class) = find_class(mir, owner) else {
        return HashMap::new();
    };
    let mut chain = vec![owner_class];
    let mut seen = HashSet::from([owner]);
    while chain.last().is_some_and(|last| last.name != declaring)
        && let Some(base) = chain.last().and_then(|last| base_class(mir, last))
        && seen.insert(base.name)
    {
        chain.push(base);
    }
    if chain.last().is_none_or(|last| last.name != declaring) {
        return HashMap::new();
    }
    chain_type_substitutions(mir, &chain)
        .pop()
        .unwrap_or_default()
}

/// The class whose body `function` is, when it is an ancestor of `owner` and
/// the body is copied into `owner`'s `impl`. A copy a frontend files under
/// `owner` itself (Python's `super()` aliases) still has a receiver of the
/// class that wrote it.
pub(crate) fn inherited_member_declaring_class(
    mir: &Mir,
    function: &MirFunction,
    owner: Symbol,
) -> Option<Symbol> {
    match function.origin {
        smelt_mir::HirOrigin::ClassMethod { class, .. }
        | smelt_mir::HirOrigin::ClassConstructor { class, .. }
            if class != owner =>
        {
            Some(class)
        }
        smelt_mir::HirOrigin::ClassMethod { .. } => {
            let receiver = function.locals.first()?;
            match mir.types.get(receiver.ty) {
                Some(Type::Class { name, .. })
                    if *name != owner && is_self_or_ancestor(mir, *name, owner) =>
                {
                    Some(*name)
                }
                _ => None,
            }
        }
        // The owner's own constructor, static methods (never copied into an
        // instance `impl`) and free bodies declare no ancestor.
        smelt_mir::HirOrigin::ClassConstructor { .. }
        | smelt_mir::HirOrigin::ClassStaticMethod { .. }
        | smelt_mir::HirOrigin::Body(_) => None,
    }
}

/// The map an inherited member copy renders its declaring class's type
/// parameters through (empty when `function` is `owner`'s own member).
pub(crate) fn inherited_member_substitution(
    mir: &Mir,
    function: &MirFunction,
    owner: Symbol,
) -> HashMap<Symbol, TypeId> {
    inherited_member_declaring_class(mir, function, owner)
        .map_or_default(|declaring| inherited_type_substitution(mir, owner, declaring))
}

/// A clone of an inherited `function` with its types rewritten into `owner`'s
/// scope, or `None` when nothing needs rewriting.
///
/// The copy is emitted inside `owner`'s `impl`, which does not declare the
/// declaring base's type parameters, so every local and cast target is
/// substituted (MIR's `inherited_types` pass interned the results). Emitting
/// from the substituted clone keeps every emitter rule that inspects a
/// `Type::TypeParam` seeing the concrete type the subclass binds.
pub(crate) fn substituted_inherited_member(
    mir: &Mir,
    function: &MirFunction,
    owner: Symbol,
) -> Option<MirFunction> {
    let declaring = inherited_member_declaring_class(mir, function, owner)?;
    let substitutions = inherited_member_substitution(mir, function, owner);
    // Without a type to rewrite, the copy differs only where it hands its
    // receiver on, which is an `owner` here and not a value of the base.
    if substitutions.is_empty() && !hands_its_receiver_on(mir, function) {
        return None;
    }
    let mut copy = function.clone();
    // An absent literal spilled into a `T` temp (`v !== undefined`) must stay
    // a literal once `T` is concrete; see `inline_absent_constant_temps`.
    let spilled: Vec<LocalId> = copy
        .locals
        .iter()
        .enumerate()
        .filter(|(_, local)| {
            matches!(
                mir.types.get(local.ty),
                Some(Type::TypeParam { name }) if substitutions.contains_key(name)
            )
        })
        .filter_map(|(index, _)| u32::try_from(index).ok().map(LocalId))
        .collect();
    smelt_mir::opt::inline_absent_constant_temps(&mut copy, &spilled);
    smelt_mir::map_function_types(&mut copy, |ty| {
        generic_bindings::substitute_existing_type(mir, ty, &substitutions)
    });
    smelt_mir::map_type_arguments(&mut copy, |ty| {
        generic_bindings::substitute_existing_type(mir, ty, &substitutions)
    });
    // A method copy's receiver is the RECEIVING class: its fields are read at
    // the flattened layout `owner` stores (whose slots are rendered at the
    // substituted types), not at the base instantiation the declaration
    // names. Only the receiver changes; every other base-typed local keeps
    // the base instantiation.
    // A method that answers its receiver (`route(..): Hono<..> { return this }`,
    // JavaScript's polymorphic `this`) answers the receiving class as well.
    if matches!(function.origin, smelt_mir::HirOrigin::ClassMethod { .. })
        && let Some(owner_ty) = class_self_type(mir, owner)
    {
        if returns_the_receiver_at_its_own_class(mir, function) {
            copy.return_ty = owner_ty;
        }
        if let Some(receiver) = copy.locals.first_mut()
            && matches!(
                mir.types.get(receiver.ty),
                Some(Type::Class { name, .. }) if *name == declaring
            )
        {
            receiver.ty = owner_ty;
        }
    }
    Some(copy)
}

/// The type the copy of the method `function` in `owner`'s `impl` returns
/// ([`substituted_inherited_member`]).
pub(crate) fn copied_return_type(mir: &Mir, function: &MirFunction, owner: Symbol) -> TypeId {
    if inherited_copy_answers_its_class(mir, function, owner)
        && let Some(owner_ty) = class_self_type(mir, owner)
    {
        return owner_ty;
    }
    copied_member_type(mir, function, owner, function.return_ty)
}

/// `ty`, written in the method `function`, in its copy in `owner`'s `impl`.
pub(crate) fn copied_member_type(
    mir: &Mir,
    function: &MirFunction,
    owner: Symbol,
    ty: TypeId,
) -> TypeId {
    let substitution = inherited_member_substitution(mir, function, owner);
    generic_bindings::substitute_existing_type(mir, ty, &substitution)
}

/// Whether the method of `function` that `class` inherits answers `class`
/// itself: the copy in `class`'s `impl` of a method that answers its receiver.
pub(crate) fn inherited_copy_answers_its_class(
    mir: &Mir,
    function: &MirFunction,
    class: Symbol,
) -> bool {
    matches!(
        function.origin,
        smelt_mir::HirOrigin::ClassMethod { class: declaring, .. } if declaring != class
    ) && returns_the_receiver_at_its_own_class(mir, function)
}

/// Whether a method uses its receiver (local 0) as a value: it returns, stores
/// or passes it (`registry.push(this)`), and does more than read its fields and
/// call its methods.
fn hands_its_receiver_on(mir: &Mir, function: &MirFunction) -> bool {
    if !matches!(function.origin, smelt_mir::HirOrigin::ClassMethod { .. }) {
        return false;
    }
    let is_receiver = |operand: &Operand| operand.local() == Some(LocalId(0));
    let on_an_instance = |callee: &Callee| {
        matches!(callee, Callee::Static(id, _) if mir.function(*id).is_some_and(|called| {
            matches!(called.origin, smelt_mir::HirOrigin::ClassMethod { .. })
        }))
    };
    function.blocks.iter().any(|block| {
        let mut found = false;
        for statement in &block.statements {
            // A closure spells the `this` it captures itself.
            if matches!(statement.value(), Some(smelt_mir::Rvalue::Closure { .. })) {
                continue;
            }
            statement.reads(|read| {
                found |= matches!(read, smelt_mir::Read::Operand(operand) if is_receiver(operand));
            });
        }
        if let Some(Terminator::Call { callee, args, .. }) = &block.terminator
            && on_an_instance(callee)
        {
            return found || args.iter().skip(1).any(is_receiver);
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| found |= is_receiver(operand));
        }
        found
    })
}

/// Whether a method's declared return type is its own declaring class and
/// every `return` in it answers the receiver (local 0).
///
/// That is JavaScript's polymorphic `this` written in TypeScript's nominal
/// spelling, and it is the only shape whose inherited copy may be re-typed to
/// the receiving class: a method that returns a FRESHLY BUILT base instance (a
/// `clone()`-style factory) genuinely answers the base type and keeps it.
pub(crate) fn returns_the_receiver_at_its_own_class(mir: &Mir, function: &MirFunction) -> bool {
    let smelt_mir::HirOrigin::ClassMethod { class, .. } = function.origin else {
        return false;
    };
    if !matches!(
        mir.types.get(function.return_ty),
        Some(Type::Class { name, .. }) if *name == class
    ) {
        return false;
    }
    let mut saw_return = false;
    for block in &function.blocks {
        if let Some(Terminator::Return(operand)) = &block.terminator {
            saw_return = true;
            if !matches!(
                operand,
                Operand::Copy(Place::Local(LocalId(0))) | Operand::Move(Place::Local(LocalId(0)))
            ) {
                return false;
            }
        }
    }
    saw_return
}

/// The already-interned type of a class instantiated at its own parameters
/// (`Middle<T>` inside `Middle`'s `impl`), if the program spells it.
pub(crate) fn class_self_type(mir: &Mir, class: Symbol) -> Option<TypeId> {
    let declared = find_class(mir, class)?;
    let args = declared
        .type_params
        .iter()
        .map(|param| mir.types.lookup(&Type::TypeParam { name: param.name }))
        .collect::<Option<Vec<_>>>()?;
    mir.types.lookup(&Type::Class { name: class, args })
}

/// The virtual method slots of `class`'s flattened layout: function-typed
/// fields named like a method (own, inherited or abstract) of the chain.
///
/// TypeScript forbids a property and a method of the same name, so such a
/// field can only be a slot the frontend synthesized for overridable dispatch
/// (`add_virtual_class_method_fields`).
pub(crate) fn own_virtual_slot_names(mir: &Mir, class: &MirClass) -> Vec<Symbol> {
    let mut method_names: HashSet<Symbol> = effective_class_methods(mir, class)
        .into_iter()
        .filter_map(|id| mir.functions.get(usize::try_from(id.0).ok()?))
        .filter_map(class_method_name)
        .collect();
    let mut current = Some(class);
    let mut seen = HashSet::new();
    while let Some(level) = current
        && seen.insert(level.name)
    {
        method_names.extend(level.abstract_methods.iter().map(|method| method.name));
        current = base_class(mir, level);
    }
    effective_class_fields(mir, class)
        .into_iter()
        .filter(|field| {
            method_names.contains(&field.name)
                && matches!(mir.types.get(field.ty), Some(Type::Function(_)))
        })
        .map(|field| field.name)
        .collect()
}

/// Whether a `Type::Class { name }` renders as the erased `SmeltUnknown`
/// carrier: it names no class or interface of this crate and no stdlib class
/// with a concrete runtime type (`Date` is the common case).
///
/// A modeled class with a CONCRETE generated Rust type never erases: that is
/// the whole point of modeling it. Asked of the registry
/// (`StdlibClass::has_concrete_runtime_type`) rather than of a list of
/// spellings — the list is what silently omitted `ArrayBuffer` when the
/// typed-array family became concrete. Shared by the emitter and by the
/// prelude's "does this crate need the carrier" question, which must agree.
pub(crate) fn class_name_renders_erased(mir: &Mir, name: Symbol) -> bool {
    if !mir.has_class(name)
        && mir.symbols.get(name).is_some_and(|type_name| {
            smelt_stdlib::typescript_stdlib_class(type_name)
                .is_some_and(smelt_stdlib::StdlibClass::has_concrete_runtime_type)
        })
    {
        return false;
    }
    !mir.has_class(name) && !mir.has_interface(name)
}

/// Return the flattened method set for a class: its own methods plus every
/// inherited one it does not override.
///
/// Smelt flattens inheritance — a subclass struct stores its base's fields
/// inline (see [`effective_class_fields`]) and there is no base value to
/// delegate to at runtime. Rust has no method inheritance either, so a base
/// method is only callable on a subclass receiver if it is emitted into the
/// subclass's own `impl` block.
///
/// Without this, a class body that calls an inherited method lowered fine in
/// the frontend (method resolution walks the base chain) but emitted Rust that
/// does not compile: `self.fetch()` on a `B` whose `fetch` lives in `impl A`
/// fails with `no method named 'fetch' found for reference '&B'`.
///
/// Ordering matches [`effective_class_fields`]: base methods first, then the
/// class's own, with an override *replacing* the inherited slot in place so a
/// subclass never emits two methods of the same name. Re-emitting the base body
/// under the subclass is sound precisely because of flattening: every field the
/// base body touches exists on the subclass, and any sibling method it calls is
/// itself inherited by the same rule.
pub(crate) fn effective_class_methods(mir: &Mir, class: &MirClass) -> Vec<FuncId> {
    // The declaring classes from the root towards `class`, so a base's methods
    // come first and an override replaces the inherited one in place: the
    // MRO's under multiple inheritance, else the single-inheritance chain.
    let owners: Vec<&MirClass> = if mir.in_multiple_inheritance_hierarchy(class.name) {
        mir.class_mro(class.name)
            .into_iter()
            .rev()
            .filter_map(|owner_name| find_class(mir, owner_name))
            .collect()
    } else {
        let mut chain = vec![class];
        let mut seen = HashSet::from([class.name]);
        while let Some(base) = chain.last().and_then(|last| base_class(mir, last)) {
            if !seen.insert(base.name) {
                break;
            }
            chain.push(base);
        }
        chain.reverse();
        chain
    };
    // An override is found by source method name in a map: a linear `find`
    // per method, re-run for every level of the chain, made a long `extends`
    // chain cubic (#571). A function that is not a class method has no name,
    // overrides nothing and is always appended.
    let mut methods: Vec<FuncId> = Vec::new();
    let mut slots: HashMap<Symbol, usize> = HashMap::new();
    for owner in owners {
        for method in &owner.methods {
            let name = usize::try_from(method.0)
                .ok()
                .and_then(|index| mir.functions.get(index))
                .and_then(class_method_name);
            if let Some(slot) = name.and_then(|named| slots.get(&named).copied()) {
                if let Some(existing) = methods.get_mut(slot) {
                    *existing = *method;
                }
            } else {
                if let Some(named) = name {
                    slots.insert(named, methods.len());
                }
                methods.push(*method);
            }
        }
    }
    methods
}

/// Whether an instance of `class` answers the property `name` by a member of the
/// class or of one it extends: a field of any visibility, an accessor or a
/// method, abstract ones included.
pub(crate) fn class_declares(mir: &Mir, class: &MirClass, name: Symbol) -> bool {
    let method = |id: &FuncId| {
        usize::try_from(id.0)
            .ok()
            .and_then(|index| mir.functions.get(index))
            .and_then(class_method_name)
            == Some(name)
    };
    effective_class_fields(mir, class)
        .iter()
        .any(|field| field.name == name)
        || effective_class_methods(mir, class).iter().any(method)
        || std::iter::successors(Some(class.name), |own| find_class(mir, *own)?.base)
            // An `extends` cycle is refused earlier; the bound keeps this total.
            .take(mir.classes.len())
            .chain(mir.class_mro(class.name))
            .filter_map(|own| find_class(mir, own))
            .any(|own| {
                own.descriptors.iter().any(|found| found.name == name)
                    || own.own_methods.iter().any(|found| found.name == name)
                    || own.abstract_methods.iter().any(|found| found.name == name)
            })
}

/// The class `class` directly extends, when it extends one this crate declares.
fn base_class<'mir>(mir: &'mir Mir, class: &MirClass) -> Option<&'mir MirClass> {
    let base = class.base?;
    find_class(mir, base)
}

/// Render a primitive class-level value captured by specialization.
///
/// Static members are emitted as associated getter functions because owned
/// values such as `String` cannot be Rust `const` items. `ty` is the member's
/// type: it says whether a string value is a JavaScript string (`JsString`,
/// anything but a Python `str`) and whether an integer is a Python `int`.
pub(crate) fn materialized_static_value(
    literal: Option<&smelt_hir::Literal>,
    ty: Option<&Type>,
) -> RustExpr {
    let js_text = ty != Some(&Type::PyStr);
    match literal {
        Some(smelt_hir::Literal::Int(value)) if ty == Some(&Type::PyInt) => {
            crate::py_int::literal_expr(&value.to_string())
        }
        Some(smelt_hir::Literal::BigInt(digits)) if ty == Some(&Type::PyInt) => {
            crate::py_int::literal_expr(digits)
        }
        Some(smelt_hir::Literal::Bool(value)) => RustExpr::chain(value.to_string()),
        Some(smelt_hir::Literal::Int(value)) => RustExpr::chain(value.to_string()),
        Some(smelt_hir::Literal::Float(value)) if value.is_nan() => RustExpr::atom("f64::NAN"),
        Some(smelt_hir::Literal::Float(value))
            if value.is_infinite() && value.is_sign_positive() =>
        {
            RustExpr::atom("f64::INFINITY")
        }
        Some(smelt_hir::Literal::Float(value)) if value.is_infinite() => {
            RustExpr::atom("f64::NEG_INFINITY")
        }
        Some(smelt_hir::Literal::Float(value)) => RustExpr::chain(format!("{value:?}")),
        Some(smelt_hir::Literal::String(value)) if js_text => RustExpr::js_string_literal(value),
        Some(smelt_hir::Literal::StringUnits(units)) => RustExpr::js_string_units_literal(units),
        Some(smelt_hir::Literal::String(value)) => RustExpr::string_literal(value),
        Some(smelt_hir::Literal::BigInt(digits)) => crate::bigint_prelude::literal_expr(digits),
        Some(
            smelt_hir::Literal::Symbol(_)
            | smelt_hir::Literal::Undefined
            | smelt_hir::Literal::None
            | smelt_hir::Literal::Declined,
        )
        | None => RustExpr::atom("Default::default()"),
    }
}

/// Return the Rust-valid field layout for an interface.
///
/// TypeScript interface inheritance and utility-type expansion can present the
/// same source property more than once. Rust structs cannot contain duplicate
/// field identifiers, so codegen keeps the last field for each sanitized Rust
/// name. This mirrors source member lookup where later, more specific
/// declarations describe the effective surface while keeping generated storage
/// valid.
pub(crate) fn effective_interface_fields(mir: &Mir, interface: &MirInterface) -> Vec<MirField> {
    // Keyed by the field's symbol in a map (the linear `find` made a long
    // `extends` chain cubic). Not by its rendering: two symbols that render
    // alike are two fields, which the name plan renames apart
    // (`names::RustNames::field`), where keying by rendering merged them.
    let mut fields: Vec<MirField> = Vec::new();
    let mut slots: HashMap<Symbol, usize> = HashMap::new();
    for field in &interface.fields {
        if let Some(existing) = slots
            .get(&field.name)
            .and_then(|slot| fields.get_mut(*slot))
        {
            *existing = field.clone();
        } else {
            slots.insert(field.name, fields.len());
            fields.push(field.clone());
        }
    }
    in_key_order(mir, &mut fields);
    fields
}

/// Puts `fields` in the order JavaScript lists the keys of an object in: those
/// that are an array index first, by number, then the others as declared.
pub(crate) fn in_key_order(mir: &Mir, fields: &mut [MirField]) {
    fields.sort_by_key(|field| {
        mir.names
            .get(field.name)
            .or_else(|| mir.symbols.get(field.name))
            .and_then(crate::json_typed::array_index_key)
            .unwrap_or(u32::MAX)
    });
}

/// The field `name` of [`effective_interface_fields`], without the others: a
/// literal asks for each of its properties.
pub(crate) fn interface_field(interface: &MirInterface, name: Symbol) -> Option<&MirField> {
    interface.fields.iter().rfind(|field| field.name == name)
}

/// The name of the copy of the ancestor method `function` that a `super` call
/// reaches on a subclass, whose own method of that name is the override.
///
/// Composed from the planned class and method names after the emitter's
/// `smelt_super_` prefix, which no source member name can carry.
pub(crate) fn super_copy_name(context: &EmitContext, function: &MirFunction) -> Option<String> {
    let smelt_mir::HirOrigin::ClassMethod { class, method, .. } = function.origin else {
        return None;
    };
    Some(format!(
        "smelt_super_{}_{}",
        context.names().type_name(class).ok()?,
        context.names().method(method)?
    ))
}

/// Whether calling the method `function` on a receiver of class `receiver` is
/// a `super` call: `function` is declared on a strict ancestor, and the method
/// of that name `receiver` has is another one.
pub(crate) fn is_super_call(
    mir: &Mir,
    layouts: &ClassLayouts,
    receiver: Symbol,
    function: FuncId,
) -> bool {
    let Some(declared) = usize::try_from(function.0)
        .ok()
        .and_then(|index| mir.functions.get(index))
    else {
        return false;
    };
    let smelt_mir::HirOrigin::ClassMethod { class, method, .. } = declared.origin else {
        return false;
    };
    if class == receiver {
        return false;
    }
    let Some(receiver_class) = find_class(mir, receiver) else {
        return false;
    };
    layouts
        .of(mir, receiver_class)
        .method(method)
        .is_some_and(|resolved| resolved != function)
}

/// Every (subclass, ancestor method) pair a `super` call in `mir` reaches, so
/// the subclass can carry a copy of that method under [`super_copy_name`].
pub(crate) fn super_calls(mir: &Mir, layouts: &ClassLayouts) -> Vec<(Symbol, FuncId)> {
    let mut found = Vec::new();
    let bodies = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (&closure.locals, &closure.blocks)),
        );
    for (locals, blocks) in bodies {
        for block in blocks {
            if let Some((Some(receiver), function)) = called_on(mir, locals, block)
                && is_super_call(mir, layouts, receiver, function)
                && !found.contains(&(receiver, function))
            {
                found.push((receiver, function));
            }
        }
    }
    found
}

/// The function `block` calls by its name, with the class its first argument is held
/// at, `None` for a value of no class.
fn called_on(
    mir: &Mir,
    locals: &[LocalDecl],
    block: &smelt_mir::BasicBlock,
) -> Option<(Option<Symbol>, FuncId)> {
    let Some(Terminator::Call {
        callee: Callee::Static(function, _),
        args,
        ..
    }) = &block.terminator
    else {
        return None;
    };
    let held_at = args
        .first()
        .and_then(Operand::local)
        .and_then(|receiver| locals.get(usize::try_from(receiver.0).ok()?))
        .and_then(|local| mir.types.get(local.ty));
    let class = match held_at {
        Some(Type::Class { name, .. }) => Some(*name),
        _ => None,
    };
    Some((class, *function))
}

/// Whether `method` is a Python `__init__`.
pub(crate) fn is_python_initializer(mir: &Mir, method: &MirFunction) -> bool {
    matches!(method.origin, smelt_mir::HirOrigin::ClassMethod { method: name, .. }
        if mir.symbols.source(name) == Some("__init__"))
        && method.language == smelt_hir::Language::Python
}

/// The `__init__`s the program calls on an instance it did not just make
/// (`self.__init__()` in a `reset`), so that an override may have to answer.
/// A constructor's own call, a `super().__init__()` and a `Base.__init__(self)` each
/// name one body.
pub(crate) fn initializers_called_again(mir: &Mir, layouts: &ClassLayouts) -> HashSet<FuncId> {
    let functions = mir
        .functions
        .iter()
        .filter(|function| {
            !matches!(
                function.origin,
                smelt_mir::HirOrigin::ClassConstructor { .. }
            )
        })
        .map(|function| (&function.locals, &function.blocks));
    let closures = mir
        .closures
        .iter()
        .map(|closure| (&closure.locals, &closure.blocks));
    let calls = functions
        .chain(closures)
        .flat_map(|(locals, blocks)| blocks.iter().map(move |block| (locals, block)))
        .filter_map(|(locals, block)| called_on(mir, locals, block));
    calls
        .filter(|(receiver, callee)| {
            mir.function(*callee)
                .is_some_and(|function| is_python_initializer(mir, function))
                && !receiver.is_some_and(|class| is_super_call(mir, layouts, class, *callee))
        })
        .map(|(_, callee)| callee)
        .collect()
}

/// Whether `ancestor` is `class` or one of the classes it extends.
pub(crate) fn is_self_or_ancestor(mir: &Mir, ancestor: Symbol, class: Symbol) -> bool {
    let mut current = Some(class);
    for _ in 0..64_u32 {
        let Some(name) = current else {
            return false;
        };
        if name == ancestor {
            return true;
        }
        current = find_class(mir, name).and_then(|found| found.base);
    }
    false
}

/// One static field a per-evaluation subclass's statics frame inherits from
/// its base frame (`decls::evaluation_statics` in the TypeScript frontend):
/// read through the frame's accessor descriptor, and an own property of the
/// subclass only once the subclass has written it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InheritedStaticSlot {
    /// The static field's name, the descriptor's.
    pub(crate) name: Symbol,
    /// The hidden bool field saying whether the subclass wrote its own value.
    pub(crate) own: Symbol,
    /// The hidden field holding that value.
    pub(crate) shadow: Symbol,
    /// The shadow field's type (`T | undefined`).
    pub(crate) shadow_ty: TypeId,
}

/// The inherited statics of statics frame `class`: one per accessor
/// descriptor whose hidden own-flag (`__smelt_own_<name>`) and shadow
/// (`__smelt_shadow_<name>`) fields the frame declares, each suffixed by the
/// frame's chain level. Empty for any other class.
pub(crate) fn inherited_static_slots(mir: &Mir, class: &MirClass) -> Vec<InheritedStaticSlot> {
    if class.statics_of.is_none() {
        return Vec::new();
    }
    let field_named = |prefix: &str| {
        class.fields.iter().find(|candidate| {
            mir.symbols.get(candidate.name).is_some_and(|name| {
                name.strip_prefix(prefix).is_some_and(|rest| {
                    rest.is_empty()
                        || rest.strip_prefix('_').is_some_and(|level| {
                            !level.is_empty() && level.bytes().all(|byte| byte.is_ascii_digit())
                        })
                })
            })
        })
    };
    class
        .descriptors
        .iter()
        .filter_map(|descriptor| {
            let spelling = mir.symbols.get(descriptor.name)?;
            let own = field_named(&format!("__smelt_own_{spelling}"))?;
            let shadow = field_named(&format!("__smelt_shadow_{spelling}"))?;
            Some(InheritedStaticSlot {
                name: descriptor.name,
                own: own.name,
                shadow: shadow.name,
                shadow_ty: shadow.ty,
            })
        })
        .collect()
}

/// The type the accessor of the static `field` returns: what its storage holds,
/// which for a Python class attribute given by a store alone is an optional,
/// absent until then.
pub(crate) fn static_accessor_ty(mir: &Mir, field: &smelt_mir::MirStaticField) -> TypeId {
    field
        .global
        .filter(|_| field.inherited.is_none())
        .and_then(|index| mir.globals.get(usize::try_from(index).ok()?))
        .map_or(field.ty, |global| global.ty)
}

/// The read of an inherited static `field` of a class, from inside or outside
/// the class's `impl`: a call of its getter (`Class::__smelt_get_x()`), which
/// answers the class's own value once written and the base class's before
/// (`smelt_hir::StaticField::inherited`). `None` for a declared static.
pub(crate) fn inherited_static_read_text(
    mir: &Mir,
    context: &EmitContext,
    field: &smelt_mir::MirStaticField,
) -> Option<String> {
    let access = field.inherited?;
    let class = static_method_owner_text(mir, context, access.getter)?;
    let getter = crate::emitter::static_method_rust_name(context, access.getter).ok()?;
    Some(format!("{class}::{getter}()"))
}

/// The write of `value` (an expression of the static's type) into an
/// inherited static `field` of a class: a call of its setter.
pub(crate) fn inherited_static_write_text(
    mir: &Mir,
    context: &EmitContext,
    field: &smelt_mir::MirStaticField,
    value: &str,
) -> Option<String> {
    let access = field.inherited?;
    let class = static_method_owner_text(mir, context, access.setter)?;
    let setter = crate::emitter::static_method_rust_name(context, access.setter).ok()?;
    Some(format!("{class}::{setter}({value})"))
}

/// The Rust path of the class owning the static method `function`.
fn static_method_owner_text(mir: &Mir, context: &EmitContext, function: FuncId) -> Option<String> {
    let found = mir.functions.get(usize::try_from(function.0).ok()?)?;
    let smelt_mir::HirOrigin::ClassStaticMethod { class, .. } = found.origin else {
        return None;
    };
    context
        .names()
        .type_name(class)
        .ok()
        .map(ToString::to_string)
}

/// Whether `ancestor` is `class` or one of its declared base classes.
pub(crate) fn class_chain_contains(mir: &Mir, class: Symbol, ancestor: Symbol) -> bool {
    let mut current = Some(class);
    let mut seen = HashSet::new();
    while let Some(symbol) = current {
        if symbol == ancestor {
            return true;
        }
        if !seen.insert(symbol) {
            return false;
        }
        current = find_class(mir, symbol).and_then(|found| found.base);
    }
    false
}

/// The type arguments of the `impl` a generic class's static methods are
/// emitted in, or `None` when they share the class's own `impl`.
///
/// TypeScript forbids a static member to name a class type parameter, so a
/// static method of `class Box<T>` is generic in nothing of the class. Emitted
/// inside `impl<T> Box_<T>` it left `T` unconstrained at every call
/// (`Box_::create(..)` was E0283), and a static declaring its own `T` clashed
/// with the impl's (E0403). Its own impl names one fixed instantiation instead:
/// `SmeltUnknown` for every carried parameter when the crate has the erased
/// carrier (it meets every generated bound, should a body name `Self`), `()`
/// otherwise. A call `Box_::create(..)` then resolves through the only impl
/// that declares `create`.
pub(crate) fn static_methods_impl_args(
    context: &EmitContext,
    class: &MirClass,
    needs_unknown: bool,
) -> Option<String> {
    if class.static_methods.is_empty() {
        return None;
    }
    let placeholder = if needs_unknown { "SmeltUnknown" } else { "()" };
    let args = every_param_at(context, class, placeholder);
    (!args.is_empty()).then_some(args)
}

/// The type arguments that instantiate `class` at `placeholder` for every
/// parameter its Rust struct declares: empty when it declares none, which a
/// class whose parameters [`crate::generic_elision`] drops does not.
pub(crate) fn every_param_at(context: &EmitContext, class: &MirClass, placeholder: &str) -> String {
    let args = class
        .type_params
        .iter()
        .map(|param| listed_placeholder(context, class.name, param.name, placeholder))
        .collect();
    carried_generics_text(context, class.name, args)
}

/// Whether the static methods of `class` are emitted outside its generic
/// `impl` ([`static_methods_impl_args`]), so the class's type parameters are
/// not in scope in them.
pub(crate) fn statics_outside_class_impl(mir: &Mir, context: &EmitContext, class: Symbol) -> bool {
    find_class(mir, class)
        .is_some_and(|found| static_methods_impl_args(context, found, true).is_some())
}
