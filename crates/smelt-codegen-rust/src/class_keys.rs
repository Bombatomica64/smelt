//! How an instance of a class of the program is found as a key: of a `Map` or a
//! dict, or the member of a set.
//!
//! A JavaScript object is found as the object it is, and a Python one by `==`.
//!
//! A dict finds a key by its hash, then by being the same object or `==`. An
//! instance hashes by the `__hash__` its class has, by the fields a frozen
//! dataclass compares, or by which object it is, and one of a class that writes
//! `__eq__` and no `__hash__` cannot be hashed.
//!
//! Every collection asks its key through `SmeltKey`, whose impl for a class is
//! written here ([`class_key_impl`]). In a program with the erased runtime every
//! value that erases is a key, and a class with no rule is one by its erasure.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-private helpers, called from the class emitters"
)]

use std::collections::HashSet;

use smelt_hir::{Language, Symbol, Type, TypeId};
use smelt_mir::{FuncId, Mir, MirClassProtocol};
use smelt_stdlib::StdlibClass;

use crate::EmitError;
use crate::class_polymorphism::concrete_classes;
use crate::classes::find_class;
use crate::dataclass_equality::compared_fields;
use crate::emitter::EmitContext;
use crate::emitter::py_text_protocol::protocol_method_call;
use crate::runtime_demand::Need;
use crate::stdlib::stdlib_class_of_class_symbol;

/// What is a key of a Python dict, a member of a set, or in one: an item of a
/// tuple, a field a dataclass compares.
#[derive(Default)]
pub(crate) struct Keyed {
    /// The classes of the program. A class below one is another, since a slot of
    /// the upper holds its instances.
    pub(crate) classes: HashSet<Symbol>,
    /// The types.
    pub(crate) types: HashSet<TypeId>,
}

impl Keyed {
    /// Whether a key may be, or hold, a builtin container, which has no hash.
    fn holds_a_container(&self, mir: &Mir) -> bool {
        self.types
            .iter()
            .any(|ty| unhashable_builtin(mir, *ty).is_some() || is_unhashable_library(mir, *ty))
    }
}

/// What the Python program `mir` finds by its key.
pub(crate) fn keyed(mir: &Mir) -> Keyed {
    if !mir
        .functions
        .iter()
        .any(|function| function.language == Language::Python)
    {
        return Keyed::default();
    }
    let mut pending: Vec<TypeId> = mir
        .types
        .all()
        .iter()
        .filter_map(|ty| {
            if let Type::Dict(key, _) | Type::Set(key) = ty {
                Some(*key)
            } else {
                None
            }
        })
        .collect();
    let mut keyed = Keyed::default();
    while let Some(ty) = pending.pop() {
        if !keyed.types.insert(ty) {
            continue;
        }
        match mir.types.get(ty) {
            Some(Type::Tuple(items) | Type::Union(items)) => pending.extend(items),
            Some(Type::Optional(inner, _)) => pending.push(*inner),
            Some(Type::Class { name, args }) => {
                // The set that a frozen set is stored as is no key: its members
                // are. What a view shows is no key either.
                if !matches!(
                    stdlib_class_of_class_symbol(mir, *name),
                    Some(StdlibClass::PyFrozenSet | StdlibClass::PyDictView)
                ) {
                    pending.extend(args);
                }
                let below = mir
                    .classes
                    .iter()
                    .filter(|class| mir.class_mro(class.name).contains(name));
                for class in below {
                    keyed.classes.insert(class.name);
                    pending.extend(
                        compared_fields(mir, class.name)
                            .into_iter()
                            .flatten()
                            .map(|field| field.ty),
                    );
                }
            }
            _ => {}
        }
    }
    keyed
}

/// Whether a value of type `ty` is a key by a rule of its own, asking nothing
/// of its erasure.
///
/// In a Python program each value that can be hashed has one: a scalar is its
/// value, a tuple and a union its parts, an instance what its class says. In
/// JavaScript a number and a function have; every other key there is compared
/// by its erasure, or by an impl written against it.
pub(crate) fn key_is_typed(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(mir.types.stored(ty)) {
        Some(Type::Float | Type::Function(_) | Type::PyValue) => true,
        Some(Type::Optional(inner, _))
            if matches!(mir.types.get(*inner), Some(Type::PyInt | Type::PyStr)) =>
        {
            true
        }
        _ => crate::stdlib::is_python(mir) && python_key_is_typed(mir, ty, &mut HashSet::new()),
    }
}

/// [`key_is_typed`] of a Python program. A type of `seen` is being asked about:
/// a class may hold itself.
fn python_key_is_typed(mir: &Mir, ty: TypeId, seen: &mut HashSet<TypeId>) -> bool {
    if !seen.insert(ty) {
        return true;
    }
    match mir.types.get(mir.types.stored(ty)) {
        Some(
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::String
            | Type::PyStr
            | Type::Variants(_)
            | Type::PyValue
            | Type::None(_)
            | Type::Function(_)
            // A container is the object it is, and says that it has no hash.
            | Type::List(_)
            | Type::Dict(..)
            | Type::Set(_),
        ) => true,
        Some(Type::Optional(inner, _)) => python_key_is_typed(mir, *inner, seen),
        Some(Type::Tuple(items) | Type::Union(items)) => items
            .iter()
            .all(|item| python_key_is_typed(mir, *item, seen)),
        Some(Type::Class { name, args }) if !mir.has_class(*name) => {
            use smelt_stdlib::PyLibraryClass as Library;
            match stdlib_class_of_class_symbol(mir, *name) {
                Some(StdlibClass::PyException) => true,
                Some(StdlibClass::PyLibrary(library)) => matches!(
                    library,
                    Library::Path
                        | Library::Bytes
                        | Library::TextFile
                        | Library::BinaryFile
                        | Library::Stat
                        | Library::Pattern
                        | Library::Match
                ),
                Some(StdlibClass::PyTuple) => {
                    args.iter().all(|item| python_key_is_typed(mir, *item, seen))
                }
                // The set that holds its members is asked about by itself.
                Some(StdlibClass::PyFrozenSet) => true,
                // Each says itself whether it has a hash.
                Some(
                    StdlibClass::PyDictView
                    | StdlibClass::PyDeque
                    | StdlibClass::PyCounter
                    | StdlibClass::PyDefaultDict
                    | StdlibClass::PyOrderedDict,
                ) => true,
                _ => false,
            }
        }
        // An instance is hashed by its `__hash__`, by which object it is, or by
        // the fields it compares.
        Some(Type::Class { name, .. }) => {
            mir.classes
                .iter()
                .filter(|class| mir.class_mro(class.name).contains(name))
                .all(|class| {
                    class.type_params.is_empty()
                        && (hash_protocol(class).is_some()
                            || compared_fields(mir, class.name)
                                .into_iter()
                                .flatten()
                                .all(|field| python_key_is_typed(mir, field.ty, seen)))
                })
        }
        _ => false,
    }
}

/// What a class says of its own hash.
#[derive(Clone, Copy)]
enum SaidHash {
    /// The answer of this method.
    Method(FuncId),
    /// That it has none.
    Missing,
}

/// What `class` says of its hash, where it says anything.
fn hash_protocol(class: &smelt_mir::MirClass) -> Option<SaidHash> {
    class.protocols.iter().find_map(|protocol| {
        if let MirClassProtocol::Hash { method } = protocol {
            Some(method.map_or(SaidHash::Missing, SaidHash::Method))
        } else {
            None
        }
    })
}

/// The method by which `said` answers a hash; `None` where there is none.
fn said_method(mir: &Mir, said: SaidHash) -> Option<&smelt_mir::MirFunction> {
    match said {
        SaidHash::Method(id) => mir.function(id),
        SaidHash::Missing => None,
    }
}

/// The name of the builtin container that `ty` is, which has no hash.
fn unhashable_builtin(mir: &Mir, ty: TypeId) -> Option<&'static str> {
    match mir.types.get(ty) {
        Some(Type::List(_)) => Some("list"),
        Some(Type::Dict(..)) => Some("dict"),
        Some(Type::Set(_)) => Some("set"),
        _ => None,
    }
}

/// Whether `ty` is a library class whose instances have no hash.
fn is_unhashable_library(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::Class { name, .. })
        if !mir.has_class(*name)
            && mir.symbols.get(*name).is_some_and(smelt_stdlib::is_unhashable_py_class))
}

/// The `impl SmeltKey` of the reference class `class`, written `target`, or
/// `None` where nothing asks for one. `address` is that of the object, where it
/// says which one it is.
pub(crate) fn class_key_impl(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    address: Option<&str>,
    impl_generics: &str,
    target: &str,
    is_erased: bool,
) -> Result<Option<String>, EmitError> {
    let methods = if let Some(methods) = keyed_methods(mir, context, class)? {
        methods
    } else if !is_erased {
        return Ok(None);
    } else if context.is_widened_class(class)
        || !crate::classify::identity_keyed_classes(mir).contains(&class)
        || crate::dataclass_equality::may_compare_contents(mir, context, class)
    {
        // The object is the one its view or its fields erase to.
        return Ok(Some(key_by_erasure(impl_generics, target, "")));
    } else if let Some(address) = address {
        // `==` of two handles says whether they are of one object.
        format!(
            "    fn same_key(&self, other: &Self) -> bool {{ self == other }}\n    fn key_hash(&self) -> Option<u64> {{ Some(smelt_js_hash_one(&({address}))) }}\n"
        )
    } else {
        let own = crate::function_identity::reference_object_id(context, class, "self");
        let others = crate::function_identity::reference_object_id(context, class, "other");
        format!(
            "    fn same_key(&self, other: &Self) -> bool {{ let (smelt_own, smelt_other) = ({own}, {others}); smelt_own == smelt_other }}\n    fn key_hash(&self) -> Option<u64> {{ Some(smelt_object_member_hash_key({own})) }}\n"
        )
    };
    Ok(Some(format!(
        "impl{impl_generics} SmeltKey for {target} {{\n{methods}}}"
    )))
}

/// The line that makes the type written `target` a key by its erasure, with the
/// other methods `more`.
pub(crate) fn key_by_erasure(impl_generics: &str, target: &str, more: &str) -> String {
    let params = impl_generics
        .strip_prefix('<')
        .and_then(|text| text.strip_suffix('>'));
    match (params, more) {
        (None, "") => format!("smelt_key_by_erasure!({target});\n"),
        (Some(params), "") => format!("smelt_key_by_erasure!({{ {params} }} {target});\n"),
        (params, more) => format!(
            "smelt_key_by_erasure!({{ {} }} {target} {{\n{more}}});\n",
            params.unwrap_or_default()
        ),
    }
}

/// The methods by which an instance of the Python class `class` is a key, or
/// `None` for a class that is in none.
fn keyed_methods(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
) -> Result<Option<String>, EmitError> {
    if !context.is_keyed_class(class) {
        return Ok(None);
    }
    let mut hash = String::new();
    let can_fail = context.demand().has(Need::PyUnhashable);
    let method = if can_fail { "checked_hash" } else { "key_hash" };
    // A handle of a class with subclasses may hold an instance of any.
    if context.is_polymorphic_class(class) {
        for concrete in concrete_classes(mir, context.polymorphic_classes(), class) {
            let is_generic =
                find_class(mir, concrete).is_none_or(|found| !found.type_params.is_empty());
            if concrete == class || is_generic {
                continue;
            }
            let name = context.names().type_name(concrete)?.as_str();
            hash.push_str(&format!(
                "let smelt_any = match smelt_any.downcast::<::std::cell::RefCell<{name}Inner>>() {{ Ok(smelt_cell) => return {name}(smelt_cell).{method}(), Err(smelt_other) => smelt_other }}; "
            ));
        }
        if !hash.is_empty() {
            hash = format!("let smelt_any = self.0.clone().smelt_any(); {hash}let _ = smelt_any; ");
        }
    }
    hash.push_str(&own_hash(mir, context, class)?);
    let hashes = hash_methods(context, &hash);
    Ok(Some(format!(
        "    fn same_key(&self, other: &Self) -> bool {{ self == other }}\n{hashes}"
    )))
}

/// The methods that hash a key by `hash`: the body of `checked_hash` where some
/// type of the program cannot be hashed, else that of `key_hash`.
pub(crate) fn hash_methods(context: &EmitContext, hash: &str) -> String {
    if context.demand().has(Need::PyUnhashable) {
        format!(
            "    fn key_hash(&self) -> Option<u64> {{ self.checked_hash().unwrap_or_else(|[_, smelt_part]| smelt_panic_throw(smelt_py_unhashable(smelt_part))) }}\n    fn checked_hash(&self) -> Result<Option<u64>, [&'static str; 2]> {{ {hash} }}\n"
        )
    } else {
        format!("    fn key_hash(&self) -> Option<u64> {{ {hash} }}\n")
    }
}

/// The hash of an instance of exactly `class`, as `hash_methods` takes it.
fn own_hash(mir: &Mir, context: &EmitContext, class: Symbol) -> Result<String, EmitError> {
    let found = find_class(mir, class);
    let said = found.and_then(hash_protocol);
    let name = crate::class_identity::python_class_name(mir, class);
    let can_fail = context.demand().has(Need::PyUnhashable);
    let answer = |hash: &str| {
        if can_fail {
            format!("Ok(Some({hash}))")
        } else {
            format!("Some({hash})")
        }
    };
    if let Some(protocol) = said {
        let Some(method) = said_method(mir, protocol) else {
            return Ok(format!("Err([{name:?}, {name:?}])"));
        };
        let call = protocol_method_call(mir, context, method, ("self", ""))?;
        return Ok(answer(&format!("smelt_js_hash_one(&{call})")));
    }
    let Some(fields) = compared_fields(mir, class) else {
        return Ok(answer(
            "smelt_js_hash_one(&(::std::rc::Rc::as_ptr(&self.0) as *const () as usize))",
        ));
    };
    if let Some(part) = fields
        .iter()
        .find_map(|field| unhashable_builtin(mir, field.ty))
    {
        return Ok(format!("Err([{name:?}, {part:?}])"));
    }
    let hashes = fields
        .iter()
        .map(|field| {
            let part = context.names().field_text(mir, field.name);
            if can_fail {
                format!(
                    "match smelt_held.{part}.checked_hash() {{ Ok(Some(smelt_hash)) => smelt_hash, Ok(None) => return Ok(None), Err([_, smelt_part]) => return Err([{name:?}, smelt_part]) }}"
                )
            } else {
                format!("smelt_held.{part}.key_hash()?")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "let smelt_held = self.0.borrow(); let smelt_hashes: [u64; {}] = [{hashes}]; {}",
        fields.len(),
        answer("smelt_js_hash_one(&smelt_hashes)")
    ))
}

/// Whether some Python dict or set has keys of no static type.
pub(crate) fn has_dynamic_keys(mir: &Mir) -> bool {
    mir.types.all().iter().any(
        |ty| matches!(ty, Type::Dict(key, _) | Type::Set(key) if holds_dynamic_value(mir, *key)),
    )
}

/// Whether a Python value of no static type may be hashed: as a key, or to be
/// looked up in a set of typed ones.
pub(crate) fn hashes_dynamic_values(mir: &Mir) -> bool {
    let has = |wanted: fn(&Type) -> bool| mir.types.all().iter().any(wanted);
    has_dynamic_keys(mir)
        || has(|ty| matches!(ty, Type::Set(_))) && has(|ty| matches!(ty, Type::PyValue))
}

/// Whether a value of type `ty` holds a Python value of no static type.
fn holds_dynamic_value(mir: &Mir, ty: TypeId) -> bool {
    mir.types.get(ty).is_some_and(|kind| {
        matches!(kind, Type::PyValue)
            || kind.children().any(|child| holds_dynamic_value(mir, child))
    })
}

/// The function by which an instance of exactly `class`, held as a Python value
/// of no static type, says what its hash is made of.
pub(crate) fn dynamic_hash(
    mir: &Mir,
    context: &EmitContext,
    class: &smelt_mir::MirClass,
) -> Result<String, EmitError> {
    let said = hash_protocol(class);
    if let Some(protocol) = said {
        let Some(method) = said_method(mir, protocol) else {
            return Ok("|_| SmeltPyHashed::Unhashable".to_owned());
        };
        let call = protocol_method_call(mir, context, method, ("smelt_value", ""))?;
        return Ok(format!(
            "|smelt_value| SmeltPyHashed::Answer(SmeltPyTyped::into_py_value({call}))"
        ));
    }
    let is_reference = context.is_reference_class(class.name);
    if let Some(fields) = compared_fields(mir, class.name) {
        let held = if is_reference {
            "let smelt_value = smelt_value.0.borrow(); "
        } else {
            ""
        };
        let values = fields
            .iter()
            .map(|field| {
                let name = context.names().field_text(mir, field.name);
                format!("SmeltPyTyped::into_py_value(smelt_value.{name}.clone())")
            })
            .collect::<Vec<_>>()
            .join(", ");
        return Ok(format!(
            "|smelt_value| {{ {held}SmeltPyHashed::Fields(vec![{values}]) }}"
        ));
    }
    Ok("|_| SmeltPyHashed::Identity".to_owned())
}

/// Whether hashing some key of a Python program can raise.
pub(crate) fn hashing_can_raise(mir: &Mir) -> bool {
    let keyed = keyed(mir);
    keyed.holds_a_container(mir)
        || mir
            .classes
            .iter()
            .filter(|class| keyed.classes.contains(&class.name))
            .flat_map(|class| &class.protocols)
            .any(|protocol| {
                matches!(protocol, MirClassProtocol::Hash { method } if method
                    .and_then(|id| mir.function(id))
                    .is_none_or(|function| function.can_throw))
            })
}

/// Whether a builtin container used as a key is refused. In a program that also
/// has JavaScript source an array is a key, by which object it is.
pub(crate) fn refuses_container_keys(mir: &Mir) -> bool {
    crate::stdlib::is_python(mir) && keyed(mir).holds_a_container(mir)
}
