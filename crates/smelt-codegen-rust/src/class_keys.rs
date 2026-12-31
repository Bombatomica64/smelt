//! How an instance of a Python class is found as a dict key or a set member.
//!
//! A dict finds a key by its hash, then by being the same object or `==`. An
//! instance hashes by the `__hash__` its class has, by the fields a frozen
//! dataclass compares, or by which object it is, and one of a class that writes
//! `__eq__` and no `__hash__` cannot be hashed.
//!
//! Every collection asks a key for its hash and whether it is another through
//! `IntoSmeltUnknown::smelt_member_hash_key` and `smelt_same_member`, directly
//! or through `SmeltJsKeyEq`, so a class that is a key, or in one, writes those
//! two.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-private helpers, called from the class emitters"
)]

use std::collections::HashSet;

use smelt_hir::{Language, Symbol, Type, TypeId};
use smelt_mir::{Mir, MirClassProtocol};

use crate::EmitError;
use crate::class_polymorphism::concrete_classes;
use crate::classes::find_class;
use crate::dataclass_equality::compared_fields;
use crate::emitter::EmitContext;
use crate::emitter::py_text_protocol::protocol_method_call;
use crate::runtime_demand::Need;

/// The Python classes whose instances are the keys of a dict, the members of a
/// set, or in one: an item of a tuple, a field a dataclass compares. A class
/// below one is another, since a slot of the upper holds its instances.
pub(crate) fn keyed_classes(mir: &Mir) -> HashSet<Symbol> {
    if !mir
        .functions
        .iter()
        .any(|function| function.language == Language::Python)
    {
        return HashSet::new();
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
    let mut keyed = HashSet::new();
    let mut seen = HashSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty) {
            continue;
        }
        match mir.types.get(ty) {
            Some(Type::Tuple(items) | Type::Union(items)) => pending.extend(items),
            Some(Type::Optional(inner, _)) => pending.push(*inner),
            Some(Type::Class { name, .. }) => {
                let below = mir
                    .classes
                    .iter()
                    .filter(|class| mir.class_mro(class.name).contains(name));
                for class in below {
                    keyed.insert(class.name);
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

/// The two methods of `IntoSmeltUnknown` by which an instance of `class` is a
/// key, or `None` for a class that is in none.
pub(crate) fn member_methods(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
) -> Result<Option<String>, EmitError> {
    if !context.is_keyed_class(class) {
        return Ok(None);
    }
    let mut hash = String::new();
    let can_fail = context.demand().has(Need::PyUnhashable);
    let method = if can_fail {
        "py_member_hash"
    } else {
        "smelt_member_hash_key"
    };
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
                "let smelt_any = match smelt_any.downcast::<{record_cell}>() {{ Ok(smelt_cell) => return {name}(smelt_cell).{method}(), Err(smelt_other) => smelt_other }}; ", record_cell = crate::record_cell::cell_type(&name, "")));
        }
        if !hash.is_empty() {
            hash = format!("let smelt_any = self.0.clone().smelt_any(); {hash}let _ = smelt_any; ");
        }
    }
    hash.push_str(&own_hash(mir, context, class)?);
    let hashes = hash_methods(context, &hash);
    Ok(Some(format!(
        "fn smelt_same_member(&self, other: &Self) -> bool {{ self == other }}\n{hashes}"
    )))
}

/// The method that hashes a value as a dict's key.
pub(crate) fn key_hash_method(context: &EmitContext) -> &'static str {
    if context.demand().has(Need::PyUnhashable) {
        "py_key_hash"
    } else {
        "smelt_member_hash_key"
    }
}

/// The methods that hash a member by `hash`: the body of `py_member_hash` where
/// some type of the program cannot be hashed, else that of
/// `smelt_member_hash_key`.
pub(crate) fn hash_methods(context: &EmitContext, hash: &str) -> String {
    if context.demand().has(Need::PyUnhashable) {
        format!(
            "    fn smelt_member_hash_key(&self) -> Option<u64> {{ self.py_member_hash().unwrap_or_else(|[_, smelt_part]| smelt_panic_throw(smelt_py_unhashable(smelt_part))) }}\n    fn py_member_hash(&self) -> Result<Option<u64>, [&'static str; 2]> {{ {hash} }}\n"
        )
    } else {
        format!("    fn smelt_member_hash_key(&self) -> Option<u64> {{ {hash} }}\n")
    }
}

/// The hash of an instance of exactly `class`, as `hash_methods` takes it.
fn own_hash(mir: &Mir, context: &EmitContext, class: Symbol) -> Result<String, EmitError> {
    let found = find_class(mir, class);
    let said = found.and_then(|own| {
        own.protocols.iter().find_map(|protocol| {
            if let MirClassProtocol::Hash { method } = protocol {
                Some(*method)
            } else {
                None
            }
        })
    });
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
        let Some(method) = protocol.and_then(|id| mir.function(id)) else {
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
    let builtin = |ty: TypeId| match mir.types.get(ty) {
        Some(Type::List(_)) => Some("list"),
        Some(Type::Dict(..)) => Some("dict"),
        Some(Type::Set(_)) => Some("set"),
        _ => None,
    };
    if let Some(part) = fields.iter().find_map(|field| builtin(field.ty)) {
        return Ok(format!("Err([{name:?}, {part:?}])"));
    }
    let hashes = fields
        .iter()
        .map(|field| {
            let part = crate::record_cell::held_place(
                mir,
                context,
                class,
                ("self.0", "smelt_held"),
                field.name,
            );
            if can_fail {
                format!(
                    "match {part}.py_member_hash() {{ Ok(Some(smelt_hash)) => smelt_hash, Ok(None) => return Ok(None), Err([_, smelt_part]) => return Err([{name:?}, smelt_part]) }}"
                )
            } else {
                format!("{part}.smelt_member_hash_key()?")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "{} let smelt_hashes: [u64; {}] = [{hashes}]; {}",
        crate::record_cell::hold(context, class, "self.0", "smelt_held"),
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
    let said = class.protocols.iter().find_map(|protocol| {
        if let MirClassProtocol::Hash { method } = protocol {
            Some(*method)
        } else {
            None
        }
    });
    if let Some(protocol) = said {
        let Some(method) = protocol.and_then(|id| mir.function(id)) else {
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
            crate::record_cell::hold(context, class.name, "smelt_value.0", "smelt_held")
        } else {
            "let smelt_held = smelt_value; ".to_owned()
        };
        let values = fields
            .iter()
            .map(|field| {
                let place = crate::record_cell::held_place(
                    mir,
                    context,
                    class.name,
                    ("smelt_value.0", "smelt_held"),
                    field.name,
                );
                format!("SmeltPyTyped::into_py_value({place}.clone())")
            })
            .collect::<Vec<_>>()
            .join(", ");
        return Ok(format!(
            "|smelt_value| {{ {held}SmeltPyHashed::Fields(vec![{values}]) }}"
        ));
    }
    Ok("|_| SmeltPyHashed::Identity".to_owned())
}

/// Whether hashing some keyed class can raise.
pub(crate) fn hashing_can_raise(mir: &Mir) -> bool {
    let keyed = keyed_classes(mir);
    mir.classes
        .iter()
        .filter(|class| keyed.contains(&class.name))
        .any(|class| {
            class.protocols.iter().any(|protocol| {
                matches!(protocol, MirClassProtocol::Hash { method } if method
                    .and_then(|id| mir.function(id))
                    .is_none_or(|function| function.can_throw))
            }) || compared_fields(mir, class.name)
                .into_iter()
                .flatten()
                .any(|field| {
                    matches!(
                        mir.types.get(field.ty),
                        Some(Type::List(_) | Type::Dict(..) | Type::Set(_))
                    )
                })
        })
}
