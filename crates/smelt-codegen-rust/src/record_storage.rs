//! The value type that stores a record read at several.
//!
//! The record types one object can be read at
//! ([`smelt_mir::record_storage::shared_values`]) are stored as one: the type with
//! the values of all of them, of which each is a view (`record_view`). A program
//! may spell every one of them and not that type: [`settled`] adds it to the type
//! table before anything is planned.
//!
//! A type that names a type parameter, or that has an arm without a type of its
//! own, is left out: the first is another type at each use, and a union with the
//! second is stored erased, whose records have views of their own.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter shards"
)]

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use smelt_hir::type_normalize::rebuild_optional;
use smelt_hir::{Type, TypeId};
use smelt_mir::Mir;
use smelt_mir::record_storage::{SharedValues, shared_values};

use crate::generic_bindings::collect_type_param_occurrences;
use crate::union_storage::arm_is_concrete;

/// `mir` with the storage type of every record in its type table.
pub(crate) fn settled(mir: Cow<'_, Mir>) -> Cow<'_, Mir> {
    let missing = groups(&mir)
        .into_iter()
        .filter(|group| storage_of(group).is_none())
        .map(|group| group.all)
        .collect::<Vec<_>>();
    if missing.is_empty() {
        return mir;
    }
    let mut copy = mir.into_owned();
    let key = copy.types.intern(Type::String);
    for all in missing {
        let base = match all.arms.as_slice() {
            [only] => *only,
            _ => copy.types.intern(Type::Union(all.arms)),
        };
        let value = rebuild_optional(&mut copy.types, base, all.undefined, all.null);
        copy.types.intern(Type::Dict(key, value));
    }
    Cow::Owned(copy)
}

/// The storage's value type of each value type a record of `mir` can share its
/// entries with another at.
pub(crate) fn storages(mir: &Mir) -> HashMap<TypeId, TypeId> {
    let mut found = HashMap::new();
    for group in groups(mir) {
        if let Some(storage) = storage_of(&group) {
            found.extend(group.values.iter().map(|(value, _)| (*value, storage)));
        }
    }
    found
}

/// The value types of `mir` that one object can be read at together.
fn groups(mir: &Mir) -> Vec<SharedValues> {
    shared_values(&mir.types, &|value| {
        let mut params = HashSet::new();
        collect_type_param_occurrences(mir, value, &mut params);
        params.is_empty() && {
            let (base, ..) = smelt_hir::type_normalize::peel_optional(&mir.types, value);
            arm_is_concrete(mir, base)
        }
    })
}

/// The type of `group` that has the values of all the others.
fn storage_of(group: &SharedValues) -> Option<TypeId> {
    group
        .values
        .iter()
        .find(|(_, arms)| arms.has_all_of(&group.all))
        .map(|(value, _)| *value)
}
