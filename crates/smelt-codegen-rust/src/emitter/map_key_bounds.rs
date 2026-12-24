//! The type parameters of a function that carry JavaScript key equality.
//!
//! A parameter that keys a map the function is given carries it
//! ([`parameters_keyed_by`]).
//!
//! Keep a callback-produced Map key generic when every caller can supply
//! SameValueZero equality. A forwarding function needs the same bound, even
//! though it never touches the Map. Commit the entire chain together so an
//! unsupported instantiation leaves the original erased path intact.

use super::*;
use crate::generic_bindings::{self, TypeParamBinding};

/// Find direct map-key parameters and their transitive callback suppliers.
/// A call inside a closure has its own local table, outside `static_callers`.
/// Leave those chains unchanged until the binding analysis handles that table.
pub(super) fn plan(mir: &Mir) -> HashSet<(FuncId, Symbol)> {
    let mut bounds = parameters_keyed_by(mir);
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
            if let Some(Type::JsMap(key, _)) = mir.types.get(local.ty)
                && let Some(Type::TypeParam { name }) = mir.types.get(*key)
                && !bounds.contains(&(function.id, *name))
                && let Some(chain) = key_chain(mir, function, *name, &closure_calls)
            {
                bounds.extend(chain);
            }
        }
    }
    bounds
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

/// Walk backwards through actual call bindings. A repeated pair closes a
/// cycle, while an unresolved caller or unsupported leaf invalidates the chain.
fn key_chain(
    mir: &Mir,
    root: &MirFunction,
    key: Symbol,
    closure_calls: &HashSet<FuncId>,
) -> Option<HashSet<(FuncId, Symbol)>> {
    let mut pending = vec![(root, key)];
    let mut seen = HashSet::new();
    while let Some((function, name)) = pending.pop() {
        if !seen.insert((function.id, name)) {
            continue;
        }
        // Only a direct callback result supplies this capability. In
        // particular a list element T may be a record without key identity.
        if closure_calls.contains(&function.id)
            || !function.type_params.iter().any(|p| p.name == name)
            || !has_callback_result(mir, function, name)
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
                } else if !matches!(actual, Type::Bool | Type::Int | Type::Float | Type::String) {
                    return None;
                }
            }
        }
    }
    Some(seen)
}

/// A bare result can carry the bound directly. A nested result such as
/// `Option<K>` would require equality on a different type.
fn has_callback_result(mir: &Mir, function: &MirFunction, name: Symbol) -> bool {
    function.params.iter().any(|id| {
        let Some(local) = usize::try_from(id.0).ok().and_then(|index| function.locals.get(index)) else {
            return false;
        };
        let Some(Type::Function(callback)) = mir.types.get(local.ty) else {
            return false;
        };
        matches!(mir.types.get(callback.return_ty), Some(Type::TypeParam { name: result }) if *result == name)
    })
}
