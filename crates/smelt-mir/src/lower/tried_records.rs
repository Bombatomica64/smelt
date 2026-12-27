//! The records of bodies that were lowered and not kept.
//!
//! An instance of a generic function (`smelt_hir::instances`) is lowered to see
//! whether it settles. The object types of its body get their structs as they
//! are met, and other declarations may share them, so they stay in HIR when the
//! body is taken back. A program has no struct for an object type that nothing
//! in it mentions.

use std::collections::HashSet;

use smelt_hir::{Item, Symbol, Type, TypeId};

use crate::{Mir, MirInterface};

/// Remove the records of `krate.tried_records` that nothing in `mir` mentions.
///
/// The backend declares an enum for every union of the type table, so a record
/// in a union counts as mentioned.
pub(super) fn drop_unmentioned(krate: &smelt_hir::Crate, mir: &mut Mir) {
    let tried: HashSet<Symbol> = krate
        .tried_records
        .iter()
        .filter_map(|id| krate.items.get(usize::try_from(id.0).ok()?))
        .filter_map(|item| match item {
            Item::Interface(record) => Some(record.name),
            _ => None,
        })
        .collect();
    if tried.is_empty() {
        return;
    }
    let (mut left, others): (Vec<MirInterface>, Vec<MirInterface>) =
        std::mem::take(&mut mir.interfaces)
            .into_iter()
            .partition(|record| tried.contains(&record.name));
    let order: Vec<Symbol> = krate
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Interface(record) => Some(record.name),
            _ => None,
        })
        .collect();
    mir.interfaces = others;
    let mut pending = Vec::new();
    mir.visit_types(&mut |ty| pending.push(ty));
    let unions = mir.types.all().iter().zip(0..);
    pending.extend(
        unions
            .filter(|(ty, _)| matches!(ty, Type::Union(_)))
            .map(|(_, index)| TypeId(index)),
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
    // As HIR has them.
    let place = |record: &MirInterface| order.iter().position(|name| *name == record.name);
    mir.interfaces.sort_by_key(place);
}
