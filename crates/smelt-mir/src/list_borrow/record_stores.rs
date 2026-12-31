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

use super::{Analysis, BodyFacts, HazardRoute, ListBorrowFacts, Site, for_each_site, site_value};
use crate::{
    BodyKey, LocalId, LocalKind, Mir, MirField, Operand, Place, Read, Rvalue, Statement, Terminator,
};

/// The record fields read by a statement that may store into the same object,
/// by the body and what the statement defines (`None` for one that only
/// stores).
pub(super) type StoredReads = HashMap<(BodyKey, Option<LocalId>), HashSet<FieldRead>>;

/// A field read: the local it goes through and the member.
type FieldRead = (LocalId, Symbol);

impl ListBorrowFacts {
    /// The record fields the statement of `body` that defines `dest` has to
    /// read and let go of before it goes on, because it, or code it runs, may
    /// store into the same object.
    #[must_use]
    pub fn stored_reads(
        &self,
        body: BodyKey,
        dest: Option<LocalId>,
    ) -> Option<&HashSet<FieldRead>> {
        self.stored_reads.get(&(body, dest))
    }
}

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

/// The members of one record, each with whether an object may not lack it.
pub(super) type Members = HashMap<Symbol, bool>;

/// The members of each class and interface, inherited ones included, and
/// whether an object may not lack them.
pub(super) fn members(mir: &Mir) -> HashMap<Symbol, Members> {
    let mut found: HashMap<Symbol, Members> = HashMap::new();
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

impl OwnStore {
    /// Whether the store is into an object that `body` made itself, at a site that
    /// `counts`. No name an object had before such a site is one of it.
    pub(super) fn is_into_made(&self, body: &BodyFacts<'_>, counts: impl Fn(Site) -> bool) -> bool {
        // A variable of the source may be set by a closure, too.
        let Some(base) = self.through.filter(|base| {
            body.locals
                .get(base.index())
                .is_some_and(|decl| matches!(decl.kind, LocalKind::Temp))
        }) else {
            return false;
        };
        let (mut is_made, mut is_other) = (false, false);
        for_each_site(body.blocks, |site, statement, terminator| {
            let defined = statement
                .and_then(Statement::defs)
                .or_else(|| terminator.and_then(Terminator::defs));
            if defined == Some(base) {
                let makes = matches!(
                    site_value(statement, terminator),
                    Some(
                        Rvalue::Dict(..)
                            | Rvalue::DictCopy { .. }
                            | Rvalue::Struct { .. }
                            | Rvalue::RecordSpread { .. }
                    )
                );
                if makes && counts(site) {
                    is_made = true;
                } else {
                    is_other = true;
                }
            }
        });
        is_made && !is_other
    }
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
            for_each_site(body.blocks, |_, statement, terminator| {
                all.merge(&self.own_store(body, statement, terminator).stores);
            });
        }
        all
    }

    /// See [`ListBorrowFacts::stored_reads`].
    pub(super) fn stored_reads(&self) -> StoredReads {
        let mut found = StoredReads::new();
        let all = self.every_store();
        if all.is_empty() {
            return found;
        }
        let objects = objects(self.mir);
        for body in &self.bodies {
            for_each_site(body.blocks, |_, statement, terminator| {
                let mut reads = self.record_reads(body, statement, terminator);
                if reads.is_empty() {
                    return;
                }
                let called = self.stores_of_called_code(body, statement, terminator, &all);
                let own = self.own_store(body, statement, terminator);
                reads.retain(|((base, _), record)| {
                    // Codegen reads the value first where a statement stores
                    // through the name it reads (`v.n = v.n + 1`).
                    called.may_reach(*record, &objects)
                        || (own.through != Some(*base) && own.stores.may_reach(*record, &objects))
                });
                if !reads.is_empty() {
                    let dest = statement
                        .map_or_else(|| terminator.and_then(Terminator::defs), Statement::defs);
                    found
                        .entry((body.key, dest))
                        .or_default()
                        .extend(reads.into_iter().map(|(read, _)| read));
                }
            });
        }
        found
    }

    /// The fields of records this statement or terminator reads as values,
    /// each with the name of its record's type.
    fn record_reads(
        &self,
        body: &BodyFacts<'_>,
        statement: Option<&Statement>,
        terminator: Option<&Terminator>,
    ) -> Vec<(FieldRead, Symbol)> {
        // What the statement changes in place is not read as a value.
        let changed = site_value(statement, terminator).and_then(Rvalue::mutated_receiver);
        let mut reads = Vec::new();
        let mut visit = |operand: &Operand| {
            if Some(operand) == changed {
                return;
            }
            let Some(Place::Field { base, field }) = operand.place() else {
                return;
            };
            let Some(record) = body.local_ty(*base) else {
                return;
            };
            let held = peel_optional(&self.mir.types, record).0;
            if let Some(Type::Class { name, .. }) = self.mir.types.get(held)
                && (self.mir.has_class(*name) || self.mir.has_interface(*name))
            {
                reads.push(((*base, *field), *name));
            }
        };
        if let Some(assigned) = statement {
            assigned.reads(|read| {
                if let Read::Operand(operand) = read {
                    visit(operand);
                }
            });
        }
        if let Some(end) = terminator {
            end.reads(visit);
        }
        reads
    }
}

#[cfg(test)]
mod tests {
    //! A field is read first only where the same object may be stored into.

    use crate::list_borrow::ListBorrowFacts;
    use crate::test_programs::mir_of;

    #[test]
    fn a_field_is_read_first_where_its_object_may_be_stored_into() -> Result<(), String> {
        let types = "interface One { n: number; s: string }\n\
             interface Left { a: number }\n\
             interface Right { b: number }\n\
             interface Both { a: number; b: number }\n\
             interface Far { z: number }\n";
        for (program, stored) in [
            // One type, two names.
            (
                "function f(o: One, a: number): number { o.n = 5; return a; }\n\
                 export function g(v: One, w: One): number { return f(v, w.n); }",
                true,
            ),
            // The store is two calls down.
            (
                "function h(o: One): void { o.n = 5; }\n\
                 function f(o: One, a: number): number { h(o); return a; }\n\
                 export function g(v: One, w: One): number { return f(v, w.n); }",
                true,
            ),
            // Two views of `Both` with no member in common.
            (
                "function f(o: Left, a: number): number { o.a = 5; return a; }\n\
                 export function g(v: Left, w: Right): number { return f(v, w.b); }",
                true,
            ),
            // The statement stores itself.
            (
                "export function g(v: One, w: One): void { v.n = w.n; }",
                true,
            ),
            // No object is both.
            (
                "function f(o: Far, a: number): number { o.z = 5; return a; }\n\
                 export function g(v: Far, w: One): number { return f(v, w.n); }",
                false,
            ),
            // Nothing is stored.
            (
                "function f(o: One, a: number): number { return o.n + a; }\n\
                 export function g(v: One, w: One): number { return f(v, w.n); }",
                false,
            ),
        ] {
            let facts = ListBorrowFacts::compute(&mir_of(&format!("{types}{program}\n"))?);
            if facts.stored_reads.is_empty() == stored {
                return Err(format!("{:?}: {program}", facts.stored_reads));
            }
        }
        Ok(())
    }
}
