//! The records a value cannot be without.
//!
//! A value of `class H { q: Q }` holds a `Q`, so it takes a `Q` to make one, or to
//! make a default one. A list, a map, a function and an optional can be made with
//! nothing in them.

use std::collections::HashSet;

use crate::{Step, Symbol, Type, TypeId, TypeInterner};

/// Adds the records a value of type `ty` is made of to `found`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a walk names the types it is about"
)]
pub fn collect_required_records(types: &TypeInterner, ty: TypeId, found: &mut Vec<Symbol>) {
    types.search(ty, |_, kind| match kind {
        Type::Class { name, .. } => {
            found.push(*name);
            Step::Into
        }
        Type::Tuple(_) | Type::Union(_) | Type::Future(_) | Type::Mapped(_) => Step::Into,
        _ => Step::Past,
    });
}

/// Whether a value of `record` is made of a further value of `record`, by what
/// `required` answers for each record: the records it cannot be without.
pub fn leads_back_to_itself(record: Symbol, required: impl Fn(Symbol) -> Vec<Symbol>) -> bool {
    let mut seen = HashSet::new();
    let mut open = required(record);
    while let Some(next) = open.pop() {
        if next == record {
            return true;
        }
        if seen.insert(next) {
            open.extend(required(next));
        }
    }
    false
}
