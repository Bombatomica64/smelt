//! The records a value cannot be without.
//!
//! A value of `class H { q: Q }` holds a `Q`, so it takes a `Q` to make one, or to
//! make a default one. A list, a map, a function and an optional can be made with
//! nothing in them.

use std::collections::HashSet;

use crate::{Symbol, Type, TypeId, TypeInterner};

/// Adds the records a value of type `ty` is made of to `found`.
pub fn collect_required_records(types: &TypeInterner, ty: TypeId, found: &mut Vec<Symbol>) {
    match types.get(ty) {
        Some(Type::Class { name, args }) => {
            found.push(*name);
            for arg in args {
                collect_required_records(types, *arg, found);
            }
        }
        Some(Type::Tuple(items) | Type::Union(items)) => {
            for item in items {
                collect_required_records(types, *item, found);
            }
        }
        Some(Type::Future(item) | Type::Mapped(item)) => {
            collect_required_records(types, *item, found);
        }
        _ => {}
    }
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
