//! How much a copy at each site copies: an estimate.
//!
//! Only which of two answers with as many copies is called the cheaper depends on
//! this, not whether it is right: `x.home.street` is copied rather than `x.home`, out
//! of which the street is then moved.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};

use super::signatures::is_handle;
use super::translate::Model;
use crate::Mir;

/// No value is taken to be larger, so that sums stay exact.
const LARGEST: u64 = 64;

/// How deep records are looked into. One that holds itself has no end.
const DEEPEST: usize = 8;

/// The sizes of the types of a program.
struct Sizes<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The classes whose instances are handles.
    shared: &'mir HashSet<Symbol>,
    /// The types of the fields that each class and interface stores.
    fields: HashMap<Symbol, Vec<TypeId>>,
}

impl Sizes<'_> {
    /// How many texts, handles and other values with a copy of their own a value of
    /// type `ty` holds in itself.
    fn of(&self, ty: TypeId, depth: usize) -> u64 {
        if depth == DEEPEST || is_handle(self.mir, self.shared, ty) {
            return 1;
        }
        let sum = |items: &[TypeId]| {
            let each = items
                .iter()
                .map(|item| self.of(*item, depth.saturating_add(1)));
            each.fold(0, u64::saturating_add).min(LARGEST)
        };
        match self.mir.types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::Float
                | Type::FixedInt(_)
                | Type::Variants(_)
                | Type::None(_)
                | Type::Never,
            ) => 0,
            Some(Type::Optional(item, _)) => self.of(*item, depth),
            Some(Type::Tuple(items)) => sum(items),
            // It holds one of them.
            Some(Type::Union(items)) => {
                let each = items.iter().map(|item| self.of(*item, depth));
                each.max().unwrap_or(0)
            }
            Some(Type::Class { name, .. }) => self.fields.get(name).map_or(1, |fields| sum(fields)),
            Some(
                Type::PyInt
                | Type::BigInt
                | Type::String
                | Type::PyStr
                | Type::PyValue
                | Type::Symbol
                | Type::PropKey
                | Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_)
                | Type::List(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Function(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. }
                | Type::IndexedAccess { .. },
            )
            | None => 1,
        }
    }
}

/// The size of the value that each site of `model` hands on, at least 1.
pub(super) fn sizes(mir: &Mir, shared: &HashSet<Symbol>, model: &Model) -> Vec<u64> {
    let types = |fields: &[crate::MirField]| fields.iter().map(|field| field.ty).collect();
    let classes = mir.classes.iter().map(|it| (it.name, types(&it.fields)));
    let interfaces = mir.interfaces.iter().map(|it| (it.name, types(&it.fields)));
    let known = Sizes {
        mir,
        shared,
        fields: classes.chain(interfaces).collect(),
    };
    let mut found: HashMap<TypeId, u64> = HashMap::new();
    let mut size = |ty: TypeId| *found.entry(ty).or_insert_with(|| known.of(ty, 0).max(1));
    let sites = model.sites.iter();
    sites.map(|spot| spot.ty.map_or(1, &mut size)).collect()
}
