//! The type parameters of a function that carry JavaScript key equality.
//!
//! A parameter that keys a map the function is given carries it
//! ([`parameters_keyed_by`]).
//!
//! So does one that keys a map the function makes, when every caller can supply
//! that equality: in JavaScript a string, a number or a boolean, as a record may
//! have no identity to compare by, and in Python each type that is a key by a rule
//! of its own. A forwarding function needs the same bound, even
//! though it never touches the Map. Commit the entire chain together so an
//! unsupported instantiation leaves the original erased path intact.

use super::*;
use crate::generic_bindings::{self, TypeParamBinding};
use smelt_hir::Language;

/// What [`plan`] finds.
#[derive(Default)]
pub(crate) struct KeyBounds {
    /// The type parameters that carry key equality.
    pub(crate) params: HashSet<(FuncId, Symbol)>,
    /// What the calls give for those that key a map a function makes: each is a
    /// key, though no map of the program may name it.
    pub(crate) arguments: HashSet<TypeId>,
}

impl KeyBounds {
    /// Whether a dict keyed by one of the parameters is stored alike for every
    /// argument. Python keys a dict of its strings and integers as a record, and
    /// one of other keys as a map.
    fn has_one_storage(&self, mir: &Mir) -> bool {
        let keys_a_dict = |(id, name): &(FuncId, Symbol)| {
            let locals = mir.function(*id).map(|function| &function.locals);
            locals.into_iter().flatten().any(|local| {
                matches!(
                    mir.types.get(local.ty),
                    Some(Type::Dict(key, _))
                        if matches!(mir.types.get(*key), Some(Type::TypeParam { name: param }) if param == name)
                )
            })
        };
        let is_record =
            |ty: &TypeId| smelt_mir::shared_storage::dict_key_uses_smelt_record(&mir.types, *ty);
        !self.params.iter().any(keys_a_dict)
            || self.arguments.iter().all(is_record)
            || !self.arguments.iter().any(is_record)
    }
}

/// Find direct map-key parameters and the callers that supply them.
/// A call inside a closure has its own local table, outside `static_callers`.
/// Leave those chains unchanged until the binding analysis handles that table.
pub(crate) fn plan(mir: &Mir) -> KeyBounds {
    let mut bounds = KeyBounds {
        params: parameters_keyed_by(mir),
        arguments: HashSet::new(),
    };
    let closure_calls: HashSet<_> = mir
        .closures
        .iter()
        .flat_map(|closure| &closure.blocks)
        .filter_map(|block| {
            if let Some(Terminator::Call {
                callee: Callee::Static(target, _),
                ..
            }) = &block.terminator
            {
                Some(*target)
            } else {
                None
            }
        })
        .collect();
    for function in mir.functions.iter().filter(|f| !f.type_params.is_empty()) {
        for local in &function.locals {
            if let Some(key) = made_map_key(mir, function, local.ty)
                && let Some(Type::TypeParam { name }) = mir.types.get(key)
                && !bounds.params.contains(&(function.id, *name))
                && let Some(chain) = key_chain(mir, function, *name, &closure_calls)
            {
                bounds.params.extend(chain.params);
                bounds.arguments.extend(chain.arguments);
            }
        }
    }
    bounds
}

/// The type by which a map, a dict or a set of type `ty` that `function` makes
/// finds its keys.
fn made_map_key(mir: &Mir, function: &MirFunction, ty: TypeId) -> Option<TypeId> {
    let is_python = function.language == Language::Python;
    let made = mir.types.get(ty)?;
    if let Type::Class { name, args } = made {
        return crate::map_key_params::python_key(mir, *name, args);
    }
    let (Type::JsMap(key, _) | Type::Dict(key, _) | Type::Set(key)) = made else {
        return None;
    };
    (is_python || matches!(made, Type::JsMap(..))).then_some(*key)
}

/// The type parameters by which a parameter of the function keys a map:
/// `sizeOf<K, V>(m: Map<K, V>)`, or a class that holds such a map. Whoever made
/// the argument compared its keys, so every instance has the equality.
fn parameters_keyed_by(mir: &Mir) -> HashSet<(FuncId, Symbol)> {
    mir.functions
        .iter()
        .flat_map(|function| {
            function
                .type_params
                .iter()
                .map(|param| param.name)
                .filter(|name| {
                    function
                        .params
                        .iter()
                        .filter_map(|id| usize::try_from(id.0).ok())
                        .filter_map(|index| function.locals.get(index))
                        .any(|local| {
                            crate::map_key_params::type_param_in_dict_key(mir, local.ty, *name)
                        })
                })
                .map(|name| (function.id, name))
        })
        .collect()
}

/// Whether `ty` holds a type parameter, whose own argument this walk does not ask.
fn holds_a_param(mir: &Mir, ty: TypeId) -> bool {
    mir.types.get(ty).is_some_and(|kind| {
        matches!(kind, Type::TypeParam { .. })
            || kind.children().any(|child| holds_a_param(mir, child))
    })
}

/// Walk backwards through actual call bindings. A repeated pair closes a
/// cycle, while an unresolved caller or unsupported leaf invalidates the chain.
fn key_chain(
    mir: &Mir,
    root: &MirFunction,
    key: Symbol,
    closure_calls: &HashSet<FuncId>,
) -> Option<KeyBounds> {
    let mut pending = vec![(root, key)];
    let mut chain = KeyBounds::default();
    while let Some((function, name)) = pending.pop() {
        if !chain.params.insert((function.id, name)) {
            continue;
        }
        if closure_calls.contains(&function.id)
            || !function.type_params.iter().any(|p| p.name == name)
        {
            return None;
        }
        for caller in mir.static_callers(function.id) {
            let scope = caller.type_params.iter().map(|p| p.name).collect();
            for block in &caller.blocks {
                let Some(Terminator::Call {
                    callee: Callee::Static(target, _),
                    args,
                    ..
                }) = &block.terminator
                else {
                    continue;
                };
                if *target != function.id {
                    continue;
                }
                let bindings = generic_bindings::collect_bindings_in_scope(
                    mir,
                    function,
                    caller,
                    args,
                    &scope,
                    &|ty| crate::union_storage::union_is_concrete(mir, ty, &|_| false),
                );
                let TypeParamBinding::Concrete(ty) = bindings.get(name)? else {
                    return None;
                };
                let actual = mir.types.get(ty)?;
                if let Type::TypeParam { name: forwarded } = actual {
                    pending.push((caller, *forwarded));
                } else if matches!(actual, Type::Bool | Type::Int | Type::Float | Type::String)
                    || root.language == Language::Python
                        && !holds_a_param(mir, ty)
                        && crate::class_keys::key_is_typed(mir, ty)
                {
                    chain.arguments.insert(ty);
                } else {
                    return None;
                }
            }
        }
    }
    chain.has_one_storage(mir).then_some(chain)
}
