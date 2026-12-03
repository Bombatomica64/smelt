//! Settling the argument-list type parameters the TypeScript frontend keeps.
//!
//! A type parameter that types a rest slot (`(...args: A) => R` with `A
//! extends unknown[]`) stands for a whole argument list and reaches MIR as
//! the rest slot's own type (`docs/design/variadic-callable-generics.md`, Rule
//! A). Lifted, it is a Rust tuple parameter: `Fn(A) -> R`, instantiated at
//! `(f64, JsString)`. Erased, it must be exactly what the source erased before
//! the rule existed: the rest LIST of erased values (`SmeltList<SmeltUnknown>`),
//! the shape every rest adapter, spread and packing path is written for. A bare
//! erased type parameter renders the scalar carrier instead, which no rest path
//! accepts.
//!
//! So whether an argument list lifts is decided here, once, before any emitter
//! or measurement reads the program, by the crate's own lifting decision
//! ([`EmitContext::populate_generic_functions`]): each argument list its
//! declaring function does not keep as a real generic is rewritten, in every
//! type of the program, to the erased rest list, and dropped from the
//! function's type parameters. Rewriting can change the decision for another
//! function (a caller that handed its own list to the rewritten callee), so the
//! pass repeats until every remaining argument list lifts. Each round erases at
//! least one parameter no earlier round erased, so it terminates.
//!
//! Requirements (checked by the `argument_lists` tests and the corpora): a
//! function whose argument list lifts takes the caller's argument tuple
//! (`Fn((f64,)) -> bool`), and a function whose argument list does not lift
//! emits exactly what it emitted before the frontend kept the parameter.

use std::collections::{HashMap, HashSet};

use smelt_hir::{ErasureReason, ErasureRecord, Symbol, Type, TypeId, TypeInterner};
use smelt_mir::Mir;

use crate::EmitError;
use crate::emitter::EmitContext;

/// Settle every argument-list type parameter of `mir` (see the module docs),
/// returning the `erased-generic` records of the ones rewritten to the erased
/// rest list. Idempotent: a settled program is marked and left alone.
///
/// # Errors
///
/// Propagates an [`EmitError`] from the crate's lifting decision.
pub fn settle_argument_lists(mir: &mut Mir) -> Result<Vec<ErasureRecord>, EmitError> {
    let mut records = Vec::new();
    if mir.argument_lists_settled {
        return Ok(records);
    }
    // The interner keeps every type it ever interned, the rewritten ones
    // included, so a list already erased is still found by the scan; it is
    // excluded by name. Each round erases at least one new list, so the loop
    // ends.
    let mut settled_erased = HashSet::new();
    loop {
        let mut lists = argument_list_params(mir);
        lists.retain(|name| !settled_erased.contains(name));
        if lists.is_empty() {
            break;
        }
        let erased = unlifted_argument_lists(mir, &lists, &mut records)?;
        if erased.is_empty() {
            break;
        }
        erase_argument_lists(mir, &erased);
        settled_erased.extend(erased);
    }
    mir.argument_lists_settled = true;
    Ok(records)
}

/// Whether any function type of `mir` has an argument list in its rest slot.
pub(crate) fn has_argument_lists(mir: &Mir) -> bool {
    !argument_list_params(mir).is_empty()
}

/// Every type parameter typing a rest slot of a function type the interner
/// holds: the argument lists, the ones a previous round erased included
/// (their pre-rewrite types stay interned).
fn argument_list_params(mir: &Mir) -> HashSet<Symbol> {
    let mut lists = HashSet::new();
    for ty in mir.types.all() {
        let Type::Function(function) = ty else {
            continue;
        };
        if let Some(Type::TypeParam { name }) = function
            .rest
            .and_then(|index| function.params.get(index))
            .and_then(|rest| mir.types.get(*rest))
        {
            lists.insert(*name);
        }
    }
    lists
}

/// The argument lists in `lists` that the crate's lifting decision does not
/// keep, recording why for each one a function declares.
fn unlifted_argument_lists(
    mir: &Mir,
    lists: &HashSet<Symbol>,
    records: &mut Vec<ErasureRecord>,
) -> Result<HashSet<Symbol>, EmitError> {
    let context = EmitContext::new(mir)?;
    context.populate_generic_functions(mir)?;
    let mut declared = HashSet::new();
    let mut erased = HashSet::new();
    for function in &mir.functions {
        let own: Vec<_> = function
            .type_params
            .iter()
            .filter(|param| lists.contains(&param.name))
            .collect();
        if own.is_empty() {
            continue;
        }
        let lifted = if context.is_generic_function(function.id) {
            context.liftable_type_params(mir, function)
        } else {
            HashSet::new()
        };
        for param in own {
            declared.insert(param.name);
            if lifted.contains(&param.name) {
                continue;
            }
            erased.insert(param.name);
            let name = mir.symbols.get(param.name).unwrap_or("?");
            let owner = mir.symbols.get(function.name).unwrap_or("<anonymous>");
            let reason = context
                .type_param_refusal(mir, function, param.name)
                .unwrap_or("the body-cleanliness trial demoted the function");
            records.push(ErasureRecord::new(
                ErasureReason::ErasedGeneric,
                param.span,
                format!("{name} of {owner}: {reason}"),
            ));
        }
    }
    // A list no function declares (a class method's own parameter, which a
    // method slot cannot keep) is spelled by no Rust item.
    erased.extend(lists.difference(&declared).copied());
    Ok(erased)
}

/// Rewrite every occurrence of the parameters in `erased` to the erased rest
/// list and drop them from their declarations.
fn erase_argument_lists(mir: &mut Mir, erased: &HashSet<Symbol>) {
    let unknown = mir.types.intern(Type::Unknown);
    let rest_list = mir.types.intern(Type::List(unknown));
    let mut memo: HashMap<TypeId, TypeId> = HashMap::new();
    mir.map_types(|types, ty| erase_in(types, ty, erased, rest_list, &mut memo));
    for function in &mut mir.functions {
        function
            .type_params
            .retain(|param| !erased.contains(&param.name));
    }
    for class in &mut mir.classes {
        class
            .type_params
            .retain(|param| !erased.contains(&param.name));
    }
}

/// `ty` with every parameter in `erased` replaced by `rest_list`, interned.
fn erase_in(
    types: &mut TypeInterner,
    ty: TypeId,
    erased: &HashSet<Symbol>,
    rest_list: TypeId,
    memo: &mut HashMap<TypeId, TypeId>,
) -> TypeId {
    if let Some(done) = memo.get(&ty) {
        return *done;
    }
    let Some(kind) = types.get(ty).cloned() else {
        return ty;
    };
    let rewritten = match &kind {
        Type::TypeParam { name } if erased.contains(name) => rest_list,
        _ => {
            let mapped = kind.try_map_children(|child| {
                Some(erase_in(types, child, erased, rest_list, memo))
            });
            match mapped {
                Some(mapped) if mapped != kind => types.intern(mapped),
                _ => ty,
            }
        }
    };
    memo.insert(ty, rewritten);
    rewritten
}
