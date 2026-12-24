//! Records an erased object that contains itself may be converted to.
//!
//! ```ts
//! interface Chain { id: number; next: Chain }
//! const a: any = { id: 1 };
//! a.next = a;
//! const chain = a as Chain; // chain.next === chain
//! ```
//!
//! The conversion reads the object's fields and meets the object again. It ends
//! because each object has one typed record while it is converted: the inner
//! visit answers the record the outer one finishes
//! (`smelt-runtime/src/runtime/open_record.rs`, emitted by
//! `crate::reference_origin`).
//!
//! Only a record that is a handle can be answered before it is finished, so
//! every such record is a reference record. A shape that holds itself through
//! a collection alone (`interface Tree { kids: Tree[] }`) is a finite Rust type
//! by value, but no finite value of it is the object `t.kids[0] === t`.
//!
//! # Which records
//!
//! Those whose fields reach the record's own type, through optionals,
//! collections, tuples, unions, type arguments and other records, and which some
//! operation handles beside an erased value (`crate::absent_properties`). What a
//! function takes or a promise answers is converted when it is called or
//! settles, after the conversion of the record that holds it. `JSON.parse` into
//! a declared type builds its records from text, which contains no object twice:
//! it is no such operation, and its records keep their by-value storage.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the class classifier and the emitter"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;

use crate::classify::record_fields;

/// The records of `mir` a self-containing erased object may be converted to.
pub(crate) fn self_holding_records(mir: &Mir) -> HashSet<Symbol> {
    let mut holding = on_a_cycle(&held_records(mir));
    if !holding.is_empty() {
        let reached = crate::absent_properties::records_beside_erased_values(mir);
        holding.retain(|record| reached.contains(record));
    }
    holding
}

/// The records each record holds in its fields.
fn held_records(mir: &Mir) -> HashMap<Symbol, HashSet<Symbol>> {
    let interfaces = mir.interfaces.iter().map(|interface| interface.name);
    let classes = mir.classes.iter().map(|class| class.name);
    interfaces
        .chain(classes)
        .map(|record| {
            let types = record_fields(mir, record).into_iter().map(|field| field.ty);
            (record, records_in(mir, types))
        })
        .collect()
}

/// The records named in `types`, outside functions and promises.
fn records_in(mir: &Mir, types: impl Iterator<Item = TypeId>) -> HashSet<Symbol> {
    let mut pending: Vec<TypeId> = types.collect();
    let mut seen = HashSet::new();
    let mut records = HashSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty) {
            continue;
        }
        match mir.types.get(ty) {
            None | Some(Type::Function(_) | Type::Future(_)) => {}
            Some(found) => {
                if let Type::Class { name, .. } = found {
                    records.insert(*name);
                }
                pending.extend(found.children());
            }
        }
    }
    records
}

/// The records of `held` that hold themselves, directly or through others.
fn on_a_cycle(held: &HashMap<Symbol, HashSet<Symbol>>) -> HashSet<Symbol> {
    let reaches_itself = |record: Symbol| {
        let mut seen = HashSet::new();
        let mut pending = vec![record];
        while let Some(next) = pending.pop() {
            for part in held.get(&next).into_iter().flatten() {
                if *part == record {
                    return true;
                }
                if seen.insert(*part) {
                    pending.push(*part);
                }
            }
        }
        false
    };
    let records = held.keys().copied();
    records.filter(|record| reaches_itself(*record)).collect()
}
