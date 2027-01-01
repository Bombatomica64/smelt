//! The records of bodies that were lowered and not kept.
//!
//! An instance of a generic function (`smelt_hir::instances`) is lowered to see
//! whether it settles. The object types of its body get their structs as they
//! are met, and other declarations may share them, so they stay in HIR when the
//! body is taken back. A program has no struct for an object type that nothing
//! in it mentions, and no enum for a union that only such a body named.

use std::collections::HashSet;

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
    let mut pending: Vec<TypeId> = mir.named_types().into_iter().collect();
    pending.extend(
        mir.keyed_record_reads
            .iter()
            .flat_map(|(record, read)| [*record, *read]),
    );
    let unions = (0..).map(TypeId).zip(mir.types.all());
    pending.extend(
        unions
            .filter(|(id, ty)| matches!(ty, Type::Union(_)) && !mir.types.is_only_tried(*id))
            .map(|(id, _)| id),
    );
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
            mir.interfaces.push(record);
        }
    }
    mir.types.drop_tried(|ty| seen.contains(&ty));
    if tried.is_empty() {
        return;
    }
    // As HIR has them.
    let order: Vec<Symbol> = krate.items.iter().filter_map(record_name).collect();
    let place = |record: &MirInterface| order.iter().position(|name| *name == record.name);
    mir.interfaces.sort_by_key(place);
}
