//! Record types that can be names of one object, and the values it then holds.
//!
//! ```ts
//! const own: Record<string, string> = { a: "1" };
//! const numbers: Record<string, string | number> = own;
//! const flags: Record<string, string | boolean> = own;
//! numbers.n = 1; flags.b = true;
//! ```
//!
//! `own` is one object with three entries, a string, a number and a boolean, so
//! its storage needs a value type with all three. A record goes from one type to
//! another when one of them has every value of the other; the types it can reach
//! by such steps, in either direction, are the ones it can be read at
//! ([`shared_values`]), and the values of all of them together are the ones an
//! entry can be ([`SharedValues::all`]).

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Type, TypeId, TypeInterner};

/// The absences and the types a value type is a union of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueArms {
    /// Whether `undefined` is one.
    pub undefined: bool,
    /// Whether `null` is one.
    pub null: bool,
    /// The types.
    pub arms: Vec<TypeId>,
}

impl ValueArms {
    /// Those of `ty`; `None` for a type that says nothing of its values.
    #[must_use]
    pub fn of(types: &TypeInterner, ty: TypeId) -> Option<Self> {
        let (base, undefined, null) = peel_optional(types, ty);
        let held = types.get(base)?;
        if matches!(held, Type::Unknown) {
            return None;
        }
        let arms = if let Type::Union(items) = held {
            items.clone()
        } else {
            vec![base]
        };
        Some(Self {
            undefined,
            null,
            arms,
        })
    }

    /// Whether every value of `other` is one of these.
    #[must_use]
    pub fn has_all_of(&self, other: &Self) -> bool {
        (self.undefined || !other.undefined)
            && (self.null || !other.null)
            && other.arms.iter().all(|arm| self.arms.contains(arm))
    }

    /// Adds every value of `other`.
    fn add(&mut self, other: &Self) {
        self.undefined |= other.undefined;
        self.null |= other.null;
        for arm in &other.arms {
            if !self.arms.contains(arm) {
                self.arms.push(*arm);
            }
        }
    }
}

/// The value types one record can be read at.
#[derive(Debug, Clone)]
pub struct SharedValues {
    /// Each type with its arms, in the order of the type table.
    pub values: Vec<(TypeId, ValueArms)>,
    /// The values of all of them.
    pub all: ValueArms,
}

/// Whether the entries of a dictionary with the key type `key` are kept by
/// their text, as those of a JavaScript record.
#[must_use]
pub fn is_named_key(types: &TypeInterner, key: TypeId) -> bool {
    matches!(types.get(key), Some(Type::String | Type::PropKey))
}

/// The value types of the program's records that `accepts` takes, those that one
/// object can be read at together.
#[must_use]
pub fn shared_values(types: &TypeInterner, accepts: &dyn Fn(TypeId) -> bool) -> Vec<SharedValues> {
    let mut groups = Vec::<SharedValues>::new();
    let mut seen = std::collections::HashSet::new();
    for ty in types.all() {
        let Type::Dict(key, value) = ty else { continue };
        if !is_named_key(types, *key) || !seen.insert(*value) || !accepts(*value) {
            continue;
        }
        let Some(arms) = ValueArms::of(types, *value) else {
            continue;
        };
        let (near, mut apart): (Vec<_>, Vec<_>) = groups.into_iter().partition(|group| {
            group
                .values
                .iter()
                .any(|(_, other)| other.has_all_of(&arms) || arms.has_all_of(other))
        });
        let mut joined = SharedValues {
            values: Vec::new(),
            all: arms.clone(),
        };
        for group in near {
            joined.all.add(&group.all);
            joined.values.extend(group.values);
        }
        joined.values.push((*value, arms));
        apart.push(joined);
        groups = apart;
    }
    groups
}

#[cfg(test)]
mod tests {
    use smelt_hir::{Absence, Type, TypeId, TypeInterner};

    use super::shared_values;

    /// The record types of `values` in one table, with the ids of the values.
    fn records(values: &[&[Type]]) -> (TypeInterner, Vec<TypeId>) {
        let mut types = TypeInterner::default();
        let key = types.intern(Type::String);
        let ids = values
            .iter()
            .map(|arms| {
                let arm_ids = arms
                    .iter()
                    .map(|arm| types.intern(arm.clone()))
                    .collect::<Vec<_>>();
                let value = match arm_ids.as_slice() {
                    [only] => *only,
                    _ => types.intern(Type::Union(arm_ids)),
                };
                types.intern(Type::Dict(key, value));
                value
            })
            .collect();
        (types, ids)
    }

    /// Two types without each other's values are of one object when a third is
    /// narrower than both, whatever the order of the table.
    #[test]
    fn a_common_narrower_type_joins_two() {
        let (text, number, flag) = (Type::String, Type::Float, Type::Bool);
        let with_number: &[Type] = &[text.clone(), number.clone()];
        let with_flag: &[Type] = &[text.clone(), flag.clone()];
        let narrow: &[Type] = &[text];
        for order in [
            [narrow, with_number, with_flag],
            [with_number, with_flag, narrow],
        ] {
            let (types, _) = records(&order);
            let groups = shared_values(&types, &|_| true);
            assert_eq!(groups.len(), 1, "{order:?}");
            assert_eq!(groups.first().map(|group| group.all.arms.len()), Some(3));
        }
        let (types, _) = records(&[with_number, with_flag]);
        assert_eq!(shared_values(&types, &|_| true).len(), 2);
    }

    /// A type `accepts` refuses joins nothing.
    #[test]
    fn a_refused_type_joins_nothing() {
        let (types, ids) = records(&[
            &[Type::String],
            &[Type::String, Type::Float],
            &[Type::String, Type::Bool],
        ]);
        let narrow = ids.first().copied();
        assert_eq!(shared_values(&types, &|ty| Some(ty) != narrow).len(), 2);
    }

    /// An absence is a value like another.
    #[test]
    fn an_absence_counts() {
        let (mut types, ids) = records(&[&[Type::String], &[Type::Float]]);
        let key = types.intern(Type::String);
        for (ty, absence) in ids.iter().zip([Absence::Undefined, Absence::Null]) {
            let optional = types.intern(Type::Optional(*ty, absence));
            types.intern(Type::Dict(key, optional));
        }
        let found = shared_values(&types, &|_| true)
            .into_iter()
            .map(|group| (group.values.len(), group.all.undefined, group.all.null))
            .collect::<Vec<_>>();
        assert_eq!(found, [(2, true, false), (2, false, true)]);
    }
}
