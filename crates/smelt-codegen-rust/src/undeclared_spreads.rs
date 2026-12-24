//! Spreads of an object that has more than its type says.
//!
//! ```ts
//! interface Named { name: string }
//! interface Labeled { name: string; size?: number }
//! const n: Named = { name: "a" }; const l: Labeled = n; l.size = 2;
//! const c: Labeled = { ...n }; c.size;      // 2
//! const d: Named = { ...l }; (d as Labeled).size; // 2
//! ```
//!
//! A typed spread (`Rvalue::RecordSpread`) copies the properties a source's
//! type declares into the ones the new record's type declares. JavaScript
//! copies the object's own ones. The two differ in a program with a view of a
//! record that lacks one of the view's properties
//! (`crate::structural_views`), and only there does this module find anything:
//!
//! * a property the new record declares and a source's type does not is asked of
//!   the source's object ([`SpreadPlan::may_hold`]);
//! * a property the new record does not declare is kept beside it, when a view
//!   of that record or its JSON would show it ([`SpreadPlan::keeps`]).
//!
//! # Requirements
//!
//! For a spread source `s` and the record `r` built from it: each own property
//! of `s`'s object that no later part of the literal writes is `r`'s, at `r`'s
//! type for it, and a value that type does not have throws a `TypeError`, as a
//! read of it would. A program with no such view emits what it did.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the plan is shared by the stray plan, the runtime demand and the function emitter"
)]

use std::collections::{BTreeSet, HashSet};

use smelt_hir::{Symbol, Type};
use smelt_mir::int_bools::operand_ty;
use smelt_mir::{Mir, Operand, Place, Rvalue, Statement};

use crate::structural_views::{self, StructuralViews};

/// What the typed spreads of a program copy beyond the declared properties.
#[derive(Clone, Debug, Default)]
pub(crate) struct SpreadPlan {
    /// By the type of a spread source, the properties it does not declare and its
    /// object may have.
    held: BTreeSet<(u32, u32)>,
    /// The records whose spread literals keep what the record does not declare.
    keepers: BTreeSet<u32>,
}

/// A record and a property it does not declare.
type Undeclared = (Symbol, Symbol);

impl SpreadPlan {
    /// Those of `mir`. `kept` are the undeclared properties an object built as
    /// each record may have, and `seen` those a view of it declares; a property
    /// of `seen` that a spread may give its record joins `kept`.
    pub(crate) fn of(
        mir: &Mir,
        views: &StructuralViews,
        seen: &[Undeclared],
        kept: &mut BTreeSet<(u32, u32)>,
    ) -> Self {
        let mut plan = Self::default();
        let spreads = typed_spreads(mir);
        loop {
            let before = (kept.len(), plan.keepers.len());
            for (source, built) in &spreads {
                let own = declared(mir, *built);
                for (property, beside) in held_by(mir, views, *source, seen, kept) {
                    if own.contains(&property) {
                        continue;
                    }
                    let shown = seen.contains(&(*built, property));
                    if shown {
                        kept.insert((built.0, property.0));
                    }
                    if shown || beside {
                        plan.keepers.insert(built.0);
                    }
                }
            }
            if before == (kept.len(), plan.keepers.len()) {
                break;
            }
        }
        for (source, _) in &spreads {
            let own = declared(mir, *source);
            plan.held.extend(
                held_by(mir, views, *source, seen, kept)
                    .into_iter()
                    .filter(|(property, _)| !own.contains(property))
                    .map(|(property, _)| (source.0, property.0)),
            );
        }
        plan
    }

    /// Whether the object of a spread source of the record type `source` may
    /// have the property `property`, which that type does not declare.
    pub(crate) fn may_hold(&self, source: Symbol, property: Symbol) -> bool {
        self.held.contains(&(source.0, property.0))
    }

    /// Whether a spread literal of the record `built` keeps the properties of
    /// its sources that `built` does not declare.
    pub(crate) fn keeps(&self, built: Symbol) -> bool {
        self.keepers.contains(&built.0)
    }

    /// The records of [`Self::keeps`].
    pub(crate) fn keepers(&self) -> impl Iterator<Item = Symbol> {
        self.keepers.iter().copied().map(Symbol)
    }

    /// Whether the program has no such spread.
    pub(crate) fn is_empty(&self) -> bool {
        self.held.is_empty() && self.keepers.is_empty()
    }
}

/// Each source record type of a typed spread, with the record it builds.
fn typed_spreads(mir: &Mir) -> HashSet<(Symbol, Symbol)> {
    let mut found = HashSet::new();
    for body in mir.bodies() {
        for statement in body.blocks.iter().flat_map(|block| &block.statements) {
            let (place, value) = match statement {
                Statement::Assign { dest, value } => (Place::Local(*dest), value),
                Statement::AssignPlace { place, value } => (place.clone(), value),
                _ => continue,
            };
            let Rvalue::RecordSpread { sources, .. } = value else {
                continue;
            };
            let record_of = |operand: &Operand| {
                match mir.types.get(operand_ty(mir, body, operand)?) {
                    Some(Type::Class { name, .. }) => Some(*name),
                    _ => None,
                }
            };
            if let Some(built) = record_of(&Operand::Copy(place)) {
                found.extend(sources.iter().filter_map(record_of).map(|from| (from, built)));
            }
        }
    }
    found
}

/// The properties the record `name` declares.
fn declared(mir: &Mir, name: Symbol) -> HashSet<Symbol> {
    mir.interface_named(name)
        .map_or_default(|shape| crate::classes::effective_interface_fields(mir, shape))
        .into_iter()
        .map(|field| field.name)
        .collect()
}

/// The properties an object seen as a `source` may have that matter to some
/// view: those the record it was built as declares, and with `true` those kept
/// beside such a record.
fn held_by(
    mir: &Mir,
    views: &StructuralViews,
    source: Symbol,
    seen: &[Undeclared],
    kept: &BTreeSet<(u32, u32)>,
) -> HashSet<(Symbol, bool)> {
    let mut found = HashSet::new();
    let asked: HashSet<Symbol> = seen.iter().map(|(_, property)| *property).collect();
    for built in views.implementors(source).iter().copied().chain([source]) {
        let own: HashSet<Symbol> = structural_views::view_source_fields(mir, built)
            .into_iter()
            .flatten()
            .map(|field| field.name)
            .chain(declared(mir, built))
            .collect();
        let open = crate::json_extras::keeps_extras(mir, built);
        for property in &asked {
            if own.contains(property) {
                found.insert((*property, false));
            } else if open || kept.contains(&(built.0, property.0)) {
                found.insert((*property, true));
            }
        }
    }
    found
}
