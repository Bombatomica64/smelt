//! Which records a statement, or the code it runs, may store into.
//!
//! A record that is an object of its own keeps its fields in one cell, whatever
//! names it goes by. A read of `w.n` borrows the cell to the end of the Rust
//! statement; a store through any other name of the object (`v.n = 5` in the
//! function the statement calls, or `v.m = w.n` itself) then finds it borrowed.
//!
//! No name says which object it is, so the question is asked of types: two
//! records may be one object if some declared type has every member that both
//! require. That is so for a type and itself, for a subclass and its base, and
//! for two views of one wider shape that have no member in common.

use std::collections::{HashMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Symbol, Type, TypeId};

use super::{Analysis, BodyFacts, HazardRoute, site_value};
use crate::{BodyKey, LocalId, Mir, MirField, Operand, Place, Rvalue, Statement, Terminator};

/// The records some code may store a field into.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RecordStores {
    /// The declared types stored through.
    types: HashSet<Symbol>,
    /// Whether a store goes through a type that names no record: an erased
    /// value or a dictionary, which may be a view of any.
    untyped: bool,
}

impl RecordStores {
    /// Union `other` into `self`.
    pub(super) fn merge(&mut self, other: &Self) {
        self.types.extend(&other.types);
        self.untyped |= other.untyped;
    }

    /// Whether there is no store at all.
    pub(super) fn is_empty(&self) -> bool {
        self.types.is_empty() && !self.untyped
    }

    /// Whether one of the stores may be into an object of the type `record`.
    pub(super) fn may_reach(&self, record: Symbol, objects: &Objects) -> bool {
        self.untyped
            || self.types.contains(&record)
            || objects.get(&record).is_some_and(|own| {
                self.types
                    .iter()
                    .filter_map(|stored| objects.get(stored))
                    .any(|stored| !own.is_disjoint(stored))
            })
    }
}

/// For each class and interface, the ones whose objects can go by its type:
/// those that have every member it requires.
pub(super) type Objects = HashMap<Symbol, HashSet<Symbol>>;

/// See [`Objects`].
pub(super) fn objects(mir: &Mir) -> Objects {
    let members = members(mir);
    members
        .iter()
        .map(|(name, wanted)| {
            let fitting = members
                .iter()
                .filter(|(_, has)| {
                    wanted
                        .iter()
                        .all(|(member, required)| !required || has.contains_key(member))
                })
                .map(|(object, _)| *object)
                .collect();
            (*name, fitting)
        })
        .collect()
}

/// The members of each class and interface, inherited ones included, and
/// whether an object may not lack them.
fn members(mir: &Mir) -> HashMap<Symbol, HashMap<Symbol, bool>> {
    let mut found: HashMap<Symbol, HashMap<Symbol, bool>> = HashMap::new();
    let mut parents: Vec<(Symbol, Symbol)> = Vec::new();
    let required = |field: &MirField| {
        let optional = field.optional || peel_optional(&mir.types, field.ty).0 != field.ty;
        (field.name, !optional)
    };
    for class in &mir.classes {
        let own = found.entry(class.name).or_default();
        own.extend(class.descriptors.iter().map(|member| (member.name, true)));
        own.extend(class.fields.iter().map(required));
        let bases = class.base.iter().chain(&class.extra_bases);
        parents.extend(bases.map(|base| (class.name, *base)));
    }
    for interface in &mir.interfaces {
        let own = found.entry(interface.name).or_default();
        own.extend(interface.fields.iter().map(required));
        let extended = interface.extends.iter().map(|heritage| heritage.parent);
        parents.extend(extended.map(|parent| (interface.name, parent)));
    }
    loop {
        let mut changed = false;
        for (child, parent) in &parents {
            let inherited = found.get(parent).cloned().unwrap_or_default();
            let own = found.entry(*child).or_default();
            for (member, needed) in inherited {
                own.entry(member).or_insert_with(|| {
                    changed = true;
                    needed
                });
            }
        }
        if !changed {
            return found;
        }
    }
}

/// A field store of one statement: the record it goes through, by local, and
/// what it may reach.
#[derive(Debug, Default)]
pub(super) struct OwnStore {
    /// The local stored through.
    pub(super) through: Option<LocalId>,
    /// What the store may reach.
    pub(super) stores: RecordStores,
}

impl Analysis<'_> {
    /// The store the statement or terminator makes itself, not through code it
    /// runs: a field assignment, or a change in place of what a field holds.
    pub(super) fn own_store(
        &self,
        body: &BodyFacts<'_>,
        statement: Option<&Statement>,
        terminator: Option<&Terminator>,
    ) -> OwnStore {
        let mut own = OwnStore::default();
        match statement {
            Some(
                Statement::AssignPlace {
                    place: Place::Field { base, .. } | Place::Index { base, .. },
                    ..
                }
                | Statement::DictEntryUpdate { base, .. },
            ) => self.store_through(body, *base, &mut own),
            Some(Statement::AssignPlace {
                place: Place::Global { base, .. },
                ..
            }) => {
                if let Some(global) = usize::try_from(*base)
                    .ok()
                    .and_then(|position| self.mir.globals.get(position))
                {
                    self.store_at(global.ty, &mut own.stores);
                }
            }
            Some(
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::StorageLive(_),
            )
            | None => {}
        }
        let changed = site_value(statement, terminator).and_then(Rvalue::mutated_receiver);
        if let Some(Operand::Copy(place) | Operand::Move(place)) = changed {
            match place {
                Place::Local(local) => self.store_through(body, *local, &mut own),
                Place::Field { base, .. } => {
                    // A list is changed through its own handle.
                    let list = self
                        .place_ty(body, place)
                        .is_some_and(|ty| matches!(self.mir.types.get(ty), Some(Type::List(_))));
                    if !list {
                        self.store_through(body, *base, &mut own);
                    }
                }
                Place::Index { .. } | Place::Global { .. } => {}
            }
        }
        own
    }

    /// Note a store through `base`. A constructor's own object is new, so no
    /// record read before the call is that one.
    fn store_through(&self, body: &BodyFacts<'_>, base: LocalId, own: &mut OwnStore) {
        let constructs = matches!(body.key, BodyKey::Function(function)
            if self.mir.classes.iter().any(|class| class.constructor == Some(function)));
        if constructs && body.returns.iter().any(|value| value.reads_local(base)) {
            return;
        }
        if let Some(ty) = body.local_ty(base) {
            own.through = Some(base);
            self.store_at(ty, &mut own.stores);
        }
    }

    /// Note a store into a value of type `ty`.
    fn store_at(&self, ty: TypeId, stores: &mut RecordStores) {
        let held = peel_optional(&self.mir.types, ty).0;
        match self.mir.types.get(held) {
            Some(Type::Class { name, .. }) => {
                stores.types.insert(*name);
            }
            // Containers with a cell of their own.
            Some(Type::List(_) | Type::Set(_) | Type::JsMap(..) | Type::Tuple(_)) => {}
            Some(Type::Union(arms)) => {
                for arm in arms {
                    self.store_at(*arm, stores);
                }
            }
            _ => stores.untyped = true,
        }
    }

    /// The stores the code one statement runs may make. Code that cannot be
    /// named may make every store of the program, which are `all`.
    pub(super) fn stores_of_called_code(
        &self,
        body: &BodyFacts<'_>,
        statement: Option<&Statement>,
        terminator: Option<&Terminator>,
        all: &RecordStores,
    ) -> RecordStores {
        let effect = self.site_effect(super::Frame::root(body), statement, terminator);
        let unnamed = !effect.inv_params.is_empty()
            || !effect.inv_captures.is_empty()
            || effect.top.contains(&HazardRoute::Dynamic);
        if unnamed { all.clone() } else { effect.stores }
    }

    /// Every record store of the program.
    pub(super) fn every_store(&self) -> RecordStores {
        let mut all = RecordStores::default();
        for body in &self.bodies {
            super::for_each_site(body.blocks, |_, statement, terminator| {
                all.merge(&self.own_store(body, statement, terminator).stores);
            });
        }
        all
    }
}
