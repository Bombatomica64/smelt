//! The records of bodies that were lowered and not kept.
//!
//! An instance of a generic function (`smelt_hir::instances`) is lowered to see
//! whether it settles. The object types of its body get their structs as they
//! are met, and other declarations may share them, so they stay in HIR when the
//! body is taken back. A program has no struct for an object type that nothing
//! in it mentions, and no enum for a union that only such a body named.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Item, Symbol, Type, TypeId};

use crate::{Mir, MirInterface};

/// The name of `item`, when it is a record.
const fn record_name(item: &Item) -> Option<Symbol> {
    if let Item::Interface(record) = item {
        Some(record.name)
    } else {
        None
    }
}

/// Remove the records of `krate.tried_records` that nothing in `mir` mentions, and
/// the types that only such bodies asked for ([`smelt_hir::TypeInterner::drop_tried`]).
///
/// The backend declares an enum for every union of the type table, so a record
/// in a union counts as mentioned, but for a union those bodies alone asked for.
pub(super) fn drop_unmentioned(krate: &smelt_hir::Crate, mir: &mut Mir) {
    let tried: HashSet<Symbol> = krate
        .tried_records
        .iter()
        .filter_map(|id| krate.items.get(usize::try_from(id.0).ok()?))
        .filter_map(record_name)
        .collect();
    let mut left: Vec<MirInterface> = mir
        .interfaces
        .extract_if(.., |record| tried.contains(&record.name))
        .collect();
    let mut pending = Vec::new();
    mir.visit_types(&mut |ty| pending.push(ty));
    let unions = (0..).map(TypeId).zip(mir.types.all());
    pending.extend(
        unions
            .filter(|(id, ty)| matches!(ty, Type::Union(_)) && !mir.types.is_only_tried(*id))
            .map(|(id, _)| id),
    );
    let mut named = Vec::new();
    let mut seen = HashSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty) {
            continue;
        }
        let Some(part) = mir.types.get(ty) else {
            continue;
        };
        pending.extend(part.children());
        if let Type::Class { name, .. } = part
            && let Some(at) = left.iter().position(|record| record.name == *name)
        {
            let record = left.swap_remove(at);
            record.visit_types(&mut |held| pending.push(held));
            named.push(record);
        }
    }
    let reads = mir.keyed_record_reads.iter();
    seen.extend(reads.flat_map(|(record, read)| [*record, *read]));
    let is_spelled = |ty| seen.contains(&ty);
    mir.map_type_arguments(|types, ty| types.without_tried(ty, &is_spelled));
    mir.types.drop_tried(is_spelled);
    put_where_asked_for(named, mir);
}

/// Put each of `records` among those of `mir` where it is without the try that made it:
/// after the last one that the program asked for before it.
fn put_where_asked_for(mut records: Vec<MirInterface>, mir: &mut Mir) {
    if records.is_empty() {
        return;
    }
    let mut asked: HashMap<Symbol, u32> = HashMap::new();
    for id in mir.types.in_order() {
        if let Some(Type::Class { name, .. }) = mir.types.get(id) {
            asked.entry(*name).or_insert_with(|| mir.types.number(id));
        }
    }
    let place = |record: &MirInterface| asked.get(&record.name).copied();
    records.sort_by_key(place);
    for record in records {
        let before = |known: &MirInterface| place(known) < place(&record) && place(known).is_some();
        let last = mir.interfaces.iter().rposition(before);
        let at = last.map_or(0, |last| last.saturating_add(1));
        mir.interfaces.insert(at, record);
    }
}
