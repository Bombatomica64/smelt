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
//! ([`ProvisionalPlan`]): each argument list its
//! declaring function does not keep as a real generic is rewritten, in every
//! type of the program, to the erased rest list, and dropped from the
//! function's type parameters. Rewriting can change the decision for another
//! function (a caller that handed its own list to the rewritten callee), so the
//! pass repeats until every remaining argument list lifts. Each round erases at
//! least one parameter no earlier round erased, so it terminates.
//!
//! Callable views (Rule B) are settled here too. A parameter bounded by a
//! callable that admits every argument list (`F extends (...args: any[]) =>
//! R`) reaches MIR as itself, with its
//! [`smelt_hir::TypeParamDef::callable_view`]: the function type `(...args:
//! FArgs) => FRet` the frontend read its values as, whose parts are declared
//! after it. The decision is all or nothing per view: LIFTED, every `F` in the
//! program becomes that function type and `F` leaves its declaration, so a
//! lifted `F` renders `Rc<dyn Fn(FArgs) -> FRet>` with `FArgs` a tuple
//! parameter; DROPPED, each part becomes the type the bound gives it at the
//! same position (`FArgs` the erased rest list, `FRet` the bound's return), so
//! the view is the bound again and `F` is what it was before the rule. A view
//! lifts when the crate's lifting decision keeps every one of its parts with
//! `F` replaced; one that does not is dropped and the argument lists are
//! settled again from the unrewritten program, since a list erased only
//! because a lifted view existed may lift without it.
//!
//! Termination: the inner loop erases at least one new list per round, and
//! every restart of it drops at least one view no earlier restart dropped, so
//! the pass runs at most `(views + 1) * (lists + 1)` rounds. That is a
//! consequence, not a limit the code has: a round that changes nothing is an
//! error.
//!
//! A record keeps an argument list too (`type Handle<A extends any[]> = { call:
//! (...args: A) => void }` is `struct Handle<A>` with a slot `Rc<dyn Fn(A)>`),
//! under a condition of its own: every use of the record gives the list a tuple,
//! or an argument list that is kept itself. At anything else the slot would hold
//! a callable of ONE erased value, so the record's list is erased, and with it
//! every list the program gives it: the values that meet in the slot have one
//! form ([`refused_record_lists`]).
//!
//! Requirements (checked by the `argument_lists` tests and the corpora): a
//! function whose argument list lifts takes the caller's argument tuple
//! (`Fn((f64,)) -> bool`), and a function whose argument list does not lift,
//! or whose callable view is dropped, emits exactly what it emitted before the
//! frontend kept the parameter.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the packing of record calls"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{ErasureReason, ErasureRecord, Symbol, Type, TypeId, TypeInterner};
use smelt_mir::Mir;

use crate::EmitError;
use crate::emitter::plan::ProvisionalPlan;

/// Settle every argument-list type parameter and callable view of `mir` (see
/// the module docs).
///
/// Returns the `erased-generic` records of the argument lists rewritten to the
/// erased rest list. Idempotent: a settled program is marked and left alone.
///
/// # Errors
///
/// Propagates an [`EmitError`] from the crate's lifting decision.
pub fn settle_argument_lists(mir: &mut Mir) -> Result<Vec<ErasureRecord>, EmitError> {
    if mir.argument_lists_settled {
        return Ok(Vec::new());
    }
    let views = callable_views(mir);
    let mut lifted: HashSet<Symbol> = views.iter().map(|view| view.param).collect();
    let (settled, records) = loop {
        let (settled, records, dropped) = settle_lists(mir, &views, &lifted)?;
        if dropped.is_empty() {
            break (settled, records);
        }
        let before = lifted.len();
        lifted.retain(|param| !dropped.contains(param));
        if lifted.len() == before {
            return Err(no_progress());
        }
    };
    *mir = settled;
    mir.argument_lists_settled = true;
    Ok(records)
}

/// One callable view: the parameter, the function type its values are read
/// as, and what each part of that type becomes when the view is dropped.
struct CallableView {
    /// The callable-bounded parameter, `F`.
    param: Symbol,
    /// The function type `F` is read as.
    view: TypeId,
    /// Each part (`FArgs`, `FRet`) with the type the bound gives it.
    parts: Vec<(Symbol, TypeId)>,
}

/// Every callable view a function of `mir` declares.
fn callable_views(mir: &Mir) -> Vec<CallableView> {
    let mut views = Vec::new();
    for function in &mir.functions {
        for param in &function.type_params {
            let (Some(view), Some(bound)) = (param.callable_view, param.constraint) else {
                continue;
            };
            let mut parts = Vec::new();
            pair_parts(&mir.types, view, bound, &mut parts);
            views.push(CallableView {
                param: param.name,
                view,
                parts,
            });
        }
    }
    views
}

/// Pair each type parameter of `view` with the subterm of `bound` at the same
/// position: the view is the bound with those subterms replaced.
fn pair_parts(
    types: &TypeInterner,
    view: TypeId,
    bound: TypeId,
    parts: &mut Vec<(Symbol, TypeId)>,
) {
    let (Some(view_kind), Some(bound_kind)) = (types.get(view), types.get(bound)) else {
        return;
    };
    if let Type::TypeParam { name } = view_kind {
        parts.push((*name, bound));
        return;
    }
    for (view_child, bound_child) in view_kind.children().zip(bound_kind.children()) {
        pair_parts(types, view_child, bound_child, parts);
    }
}

/// Settle the argument lists of `pristine` with the views in `lifted` lifted
/// and every other view dropped (see the module docs). Returns the settled
/// program, the records of the erased lists, and the lifted views a part of
/// which the crate does not keep: when any, the settled program is discarded
/// and the caller drops them.
fn settle_lists(
    pristine: &Mir,
    views: &[CallableView],
    lifted: &HashSet<Symbol>,
) -> Result<(Mir, Vec<ErasureRecord>, HashSet<Symbol>), EmitError> {
    let mut replaced: HashMap<Symbol, TypeId> = HashMap::new();
    let mut view_parts: HashMap<Symbol, Symbol> = HashMap::new();
    for view in views {
        if lifted.contains(&view.param) {
            replaced.insert(view.param, view.view);
            for (part, _) in &view.parts {
                view_parts.insert(*part, view.param);
            }
        } else {
            replaced.extend(view.parts.iter().copied());
        }
    }
    let mut records = Vec::new();
    // The interner keeps every type it ever interned, the rewritten ones
    // included, so a list already erased is still found by the scan; it is
    // excluded by name. Each round erases at least one new list, so the loop
    // ends.
    let mut erased: HashSet<Symbol> = HashSet::new();
    loop {
        let mut mir = pristine.clone();
        let mut rewrites = replaced.clone();
        // Interned only once a list is erased: a type the program never
        // spelled changes what the emitter finds in its type table.
        if !erased.is_empty() {
            let unknown = mir.types.intern(Type::Unknown);
            let rest_list = mir.types.intern(Type::List(unknown));
            rewrites.extend(erased.iter().map(|list| (*list, rest_list)));
            crate::packed_calls::pack_erased_slot_calls(&mut mir, &erased, rest_list);
        }
        rewrite_type_params(&mut mir, &rewrites);
        let mut candidates = argument_list_params(&mir);
        let lists = record_lists(&mir);
        if !lists.is_empty() {
            mir.visit_types(&mut |ty| collect_argument_lists(&mir, &lists, ty, &mut candidates));
            candidates.extend(lists.into_values().flatten().map(|(_, list)| list));
        }
        candidates.retain(|name| !rewrites.contains_key(name));
        candidates.extend(view_parts.keys().copied());
        if candidates.is_empty() {
            return Ok((mir, records, HashSet::new()));
        }
        let refused = refused_record_lists(&mir, &candidates, &mut records);
        if !refused.is_empty() {
            erased.extend(refused);
            continue;
        }
        let unlifted = unlifted_type_params(&mir, &candidates, &view_parts, &mut records)?;
        let dropped: HashSet<Symbol> = unlifted
            .iter()
            .filter_map(|part| view_parts.get(part).copied())
            .collect();
        if !dropped.is_empty() {
            return Ok((mir, Vec::new(), dropped));
        }
        if unlifted.is_empty() {
            return Ok((mir, records, dropped));
        }
        let before = erased.len();
        erased.extend(unlifted);
        if erased.len() == before {
            return Err(no_progress());
        }
    }
}

/// The argument lists of each record, by position (see [`record_lists`]).
pub(crate) type RecordLists = HashMap<Symbol, Vec<(usize, Symbol)>>;

/// The argument lists each record declares, with their positions among its type
/// parameters: the ones a rest slot of its own members spells, and the ones it
/// gives to another record's argument list.
pub(crate) fn record_lists(mir: &Mir) -> RecordLists {
    let mut lists: RecordLists = HashMap::new();
    loop {
        let mut found = false;
        for interface in &mir.interfaces {
            let mut spelled = HashSet::new();
            let mut visit = |ty| collect_argument_lists(mir, &lists, ty, &mut spelled);
            for field in &interface.fields {
                visit(field.ty);
            }
            for (index, param) in interface.type_params.iter().enumerate() {
                let known = lists.entry(interface.name).or_default();
                if spelled.contains(&param.name) && !known.contains(&(index, param.name)) {
                    known.push((index, param.name));
                    found = true;
                }
            }
        }
        if !found {
            lists.retain(|_, params| !params.is_empty());
            return lists;
        }
    }
}

/// Add to `spelled` each type parameter `ty` puts in a rest slot or gives to
/// one of the argument lists in `lists`.
pub(crate) fn collect_argument_lists(
    mir: &Mir,
    lists: &RecordLists,
    ty: TypeId,
    spelled: &mut HashSet<Symbol>,
) {
    let Some(kind) = mir.types.get(ty) else {
        return;
    };
    if let Type::Function(function) = kind {
        let list = crate::generic_bindings::argument_list_slot(mir, function);
        spelled.extend(list.map(|(_, name)| name));
    } else if let Type::Class { name, args } = kind {
        let given = lists
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|(index, _)| type_param_name(mir, *args.get(*index)?));
        spelled.extend(given);
    }
    for child in kind.children() {
        collect_argument_lists(mir, lists, child, spelled);
    }
}

/// The type parameter `ty` is.
fn type_param_name(mir: &Mir, ty: TypeId) -> Option<Symbol> {
    if let Type::TypeParam { name } = mir.types.get(ty)? {
        Some(*name)
    } else {
        None
    }
}

/// The argument lists of `mir`'s records that some use gives neither a tuple
/// nor one of `candidates`, each with every list given to it (see the module
/// docs). Records why, once per record.
///
/// An argument list one record gives to another is refused by a later round:
/// its own uses then give it the erased rest list.
fn refused_record_lists(
    mir: &Mir,
    candidates: &HashSet<Symbol>,
    records: &mut Vec<ErasureRecord>,
) -> HashSet<Symbol> {
    let lists = record_lists(mir);
    if lists.is_empty() {
        return HashSet::new();
    }
    let mut uses: HashMap<Symbol, HashSet<Option<TypeId>>> = HashMap::new();
    let mut seen = HashSet::new();
    mir.visit_types(&mut |ty| collect_record_uses(mir, &lists, ty, &mut seen, &mut uses));
    for interface in &mir.interfaces {
        for heritage in &interface.extends {
            for (index, list) in lists.get(&heritage.parent).into_iter().flatten() {
                let given = heritage.args.get(*index).copied();
                uses.entry(*list).or_default().insert(given);
            }
        }
    }
    let is_kept = |given: Option<TypeId>| match given.and_then(|ty| mir.types.get(ty)) {
        Some(Type::Tuple(_)) => true,
        Some(Type::List(item)) => !matches!(mir.types.get(*item), Some(Type::Unknown)),
        Some(Type::TypeParam { name }) => candidates.contains(name),
        _ => false,
    };
    let mut refused = HashSet::new();
    for interface in &mir.interfaces {
        for (index, list) in lists.get(&interface.name).into_iter().flatten() {
            let given = uses
                .get(list)
                .map_or_default(|given| given.iter().copied().collect::<Vec<_>>());
            if given.iter().all(|ty| is_kept(*ty)) {
                continue;
            }
            refused.insert(*list);
            refused.extend(
                given
                    .into_iter()
                    .flatten()
                    .filter_map(|ty| type_param_name(mir, ty)),
            );
            let Some(param) = interface.type_params.get(*index) else {
                continue;
            };
            let name = mir.symbols.get(*list).unwrap_or("?");
            let owner = mir.symbols.get(interface.name).unwrap_or("?");
            records.push(ErasureRecord::new(
                ErasureReason::ErasedGeneric,
                param.span,
                format!("{name} of {owner}: a use gives it no argument tuple"),
            ));
        }
    }
    refused
}

/// Add what each use of a record in `ty` gives its argument lists to `uses`.
fn collect_record_uses(
    mir: &Mir,
    lists: &RecordLists,
    ty: TypeId,
    seen: &mut HashSet<TypeId>,
    uses: &mut HashMap<Symbol, HashSet<Option<TypeId>>>,
) {
    if !seen.insert(ty) {
        return;
    }
    let Some(kind) = mir.types.get(ty) else {
        return;
    };
    if let Type::Class { name, args } = kind {
        for (index, list) in lists.get(name).into_iter().flatten() {
            uses.entry(*list)
                .or_default()
                .insert(args.get(*index).copied());
        }
    }
    for child in kind.children() {
        collect_record_uses(mir, lists, child, seen, uses);
    }
}

/// The error of a round that would be the same as the one before it. The rounds
/// have no limit that could settle a list as erased instead.
fn no_progress() -> EmitError {
    EmitError::new("internal: settling the argument lists made no progress")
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

/// The type parameters in `candidates` that the crate's lifting decision does
/// not keep, recording why for each argument list a function declares that is
/// not a part of a lifted view (`view_parts`: a dropped view leaves no trace).
fn unlifted_type_params(
    mir: &Mir,
    candidates: &HashSet<Symbol>,
    view_parts: &HashMap<Symbol, Symbol>,
    records: &mut Vec<ErasureRecord>,
) -> Result<HashSet<Symbol>, EmitError> {
    let plan = ProvisionalPlan::decide(mir)?;
    let mut declared = HashSet::new();
    let mut erased = HashSet::new();
    for function in &mir.functions {
        let own: Vec<_> = function
            .type_params
            .iter()
            .filter(|param| candidates.contains(&param.name))
            .collect();
        if own.is_empty() {
            continue;
        }
        let lifted = plan.lifted_type_params(function);
        for param in own {
            declared.insert(param.name);
            if lifted.contains(&param.name) {
                continue;
            }
            erased.insert(param.name);
            if view_parts.contains_key(&param.name) {
                continue;
            }
            let name = mir.symbols.get(param.name).unwrap_or("?");
            let owner = mir.symbols.get(function.name).unwrap_or("<anonymous>");
            let reason = plan.type_param_refusal(function, param.name);
            records.push(ErasureRecord::new(
                ErasureReason::ErasedGeneric,
                param.span,
                format!("{name} of {owner}: {reason}"),
            ));
        }
    }
    declared.extend(
        record_lists(mir)
            .into_values()
            .flatten()
            .map(|(_, list)| list),
    );
    // A list no function or record declares (a class method's own parameter,
    // which a method slot cannot keep) is spelled by no Rust item.
    erased.extend(candidates.difference(&declared).copied());
    Ok(erased)
}

/// Rewrite every occurrence of each parameter in `rewrites` to its type,
/// drop it from its declaration and a record's from every use, and clear every
/// callable view: a settled program has none.
fn rewrite_type_params(mir: &mut Mir, rewrites: &HashMap<Symbol, TypeId>) {
    let mut dropped: HashMap<Symbol, HashSet<usize>> = HashMap::new();
    for interface in &mir.interfaces {
        for (index, param) in interface.type_params.iter().enumerate() {
            if rewrites.contains_key(&param.name) {
                dropped.entry(interface.name).or_default().insert(index);
            }
        }
    }
    let mut rewriting = Rewriting {
        rewrites,
        dropped: &dropped,
        memo: HashMap::new(),
    };
    mir.map_types(|types, ty| rewriting.apply(types, ty));
    for function in &mut mir.functions {
        function
            .type_params
            .retain(|param| !rewrites.contains_key(&param.name));
        for param in &mut function.type_params {
            param.callable_view = None;
        }
    }
    for class in &mut mir.classes {
        class
            .type_params
            .retain(|param| !rewrites.contains_key(&param.name));
    }
    for interface in &mut mir.interfaces {
        interface
            .type_params
            .retain(|param| !rewrites.contains_key(&param.name));
        for heritage in &mut interface.extends {
            if let Some(positions) = dropped.get(&heritage.parent) {
                heritage.args = without_positions(&heritage.args, positions);
            }
        }
    }
    mir.align_type_arguments();
}

/// `args` without the ones at `positions`.
fn without_positions(args: &[TypeId], positions: &HashSet<usize>) -> Vec<TypeId> {
    args.iter()
        .enumerate()
        .filter(|(index, _)| !positions.contains(index))
        .map(|(_, arg)| *arg)
        .collect()
}

/// One rewrite of the program's types.
struct Rewriting<'run> {
    /// What each parameter becomes.
    rewrites: &'run HashMap<Symbol, TypeId>,
    /// The type arguments each record no longer takes, by position.
    dropped: &'run HashMap<Symbol, HashSet<usize>>,
    /// The types already rewritten.
    memo: HashMap<TypeId, TypeId>,
}

impl Rewriting<'_> {
    /// `ty` rewritten, interned.
    fn apply(&mut self, types: &mut TypeInterner, ty: TypeId) -> TypeId {
        if let Some(done) = self.memo.get(&ty) {
            return *done;
        }
        let Some(mut kind) = types.get(ty).cloned() else {
            return ty;
        };
        let rewritten = if let Type::TypeParam { name } = &kind
            && let Some(replacement) = self.rewrites.get(name)
        {
            *replacement
        } else {
            let changed = if let Type::Class { name, args } = &mut kind
                && let Some(positions) = self.dropped.get(name)
            {
                *args = without_positions(args, positions);
                true
            } else {
                false
            };
            match kind.try_map_children(|child| Some(self.apply(types, child))) {
                Some(mapped) if changed || mapped != kind => types.intern(mapped),
                _ => ty,
            }
        };
        self.memo.insert(ty, rewritten);
        rewritten
    }
}
