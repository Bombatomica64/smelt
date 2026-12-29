//! The type parameters that a recursion instantiates without end.
//!
//! `depth<T>(v: T, n)` that calls `depth([v], n + 1)` needs itself at `T[]`,
//! `T[][]` and so on. It ends when it runs, and rustc, which writes one copy per
//! type, never does. Such a parameter stays erased.
//!
//! The parameters are the nodes of a graph. A call that gives the parameter `q`
//! of the function it calls a type that mentions the parameter `p` of its own
//! function leads from `p` to `q`, and grows when that type is not `p` itself.
//! The instances are without end exactly when a growing edge is on a cycle.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the emitter"
)]

use std::collections::{BTreeMap, HashMap, HashSet};

use smelt_hir::{Language, Symbol, Type, TypeArgumentValue, TypeId};
use smelt_mir::{BasicBlock, Callee, FuncId, LocalDecl, Mir, MirFunction, Operand, Terminator};

use crate::generic_bindings::{collect_type_param_occurrences, operand_type_in};
use crate::type_param_uses::for_each_body_of;
use smelt_mir::strong_components::strong_components;

/// A type parameter of a function.
type Param = (FuncId, Symbol);

/// The growing parameters among those `generics` says each function declares.
pub(crate) fn growing_params(
    mir: &Mir,
    generics: &BTreeMap<FuncId, HashSet<Symbol>>,
) -> HashSet<Param> {
    let mut edges: HashMap<Param, Vec<Param>> = HashMap::new();
    let mut growing = Vec::new();
    for caller in generics.keys().filter_map(|id| mir.function(*id)) {
        for (given, target) in instances_called(mir, caller, generics) {
            let mut sources = HashSet::new();
            collect_type_param_occurrences(mir, given, &mut sources);
            let is_whole = matches!(mir.types.get(given), Some(Type::TypeParam { .. }));
            for source in sources {
                let from = (caller.id, source);
                edges.entry(from).or_default().push(target);
                if !is_whole {
                    growing.push((from, target));
                }
            }
        }
    }
    if growing.is_empty() {
        return HashSet::new();
    }
    let component_of = strong_components(edges.keys().copied(), |node| {
        edges.get(&node).cloned().unwrap_or_default()
    });
    growing
        .into_iter()
        .filter(|(from, target)| component_of.get(from) == component_of.get(target))
        .map(|(_, target)| target)
        .collect()
}

/// What each call in `caller` gives the parameters of the function it calls.
fn instances_called(
    mir: &Mir,
    caller: &MirFunction,
    generics: &BTreeMap<FuncId, HashSet<Symbol>>,
) -> Vec<(TypeId, Param)> {
    let mut given = Vec::new();
    for_each_body_of(mir, caller, |locals, blocks, _| {
        for terminator in blocks.iter().filter_map(terminator_of) {
            let Terminator::Call {
                callee: Callee::Static(id, stated),
                args,
                ..
            } = terminator
            else {
                continue;
            };
            let (Some(params), Some(target)) = (generics.get(id), mir.function(*id)) else {
                continue;
            };
            let passed = arguments_given(mir, (locals, caller.language), target, args);
            for param in params {
                let types = match stated.of(*param) {
                    Some(TypeArgumentValue::Resolved(ty)) => vec![ty],
                    _ => passed
                        .iter()
                        .filter(|(name, _)| name == param)
                        .map(|(_, ty)| *ty)
                        .collect(),
                };
                given.extend(types.into_iter().map(|ty| (ty, (*id, *param))));
            }
        }
    });
    given
}

/// The terminator of `block`.
const fn terminator_of(block: &BasicBlock) -> Option<&Terminator> {
    block.terminator.as_ref()
}

/// The type that `args`, operands of a body with `locals`, give each type
/// parameter in the parameters of `callee`.
fn arguments_given(
    mir: &Mir,
    (locals, language): (&[LocalDecl], Language),
    callee: &MirFunction,
    args: &[Operand],
) -> Vec<(Symbol, TypeId)> {
    let mut given = Vec::new();
    for (param, arg) in callee.params.iter().zip(args) {
        let declared = callee.locals.get(param.index()).map(|local| local.ty);
        if let (Some(slot), Ok(ty)) = (declared, operand_type_in(mir, locals, language, arg)) {
            match_params(mir, slot, ty, &mut given);
        }
    }
    given
}

/// Match `given` against `declared`, part by part, and note what each type
/// parameter of `declared` is.
fn match_params(mir: &Mir, declared: TypeId, given: TypeId, found: &mut Vec<(Symbol, TypeId)>) {
    let (Some(slot), Some(value)) = (mir.types.get(declared), mir.types.get(given)) else {
        return;
    };
    if let Type::TypeParam { name } = slot {
        found.push((*name, given));
        return;
    }
    if std::mem::discriminant(slot) == std::mem::discriminant(value) {
        for (part, given_part) in slot.children().zip(value.children()) {
            match_params(mir, part, given_part, found);
        }
    }
}
