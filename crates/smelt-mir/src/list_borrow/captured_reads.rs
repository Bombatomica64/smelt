//! The statements that read a captured variable while they run a closure that
//! may write it.
//!
//! A variable a closure writes is held in a cell the closure shares, and a
//! read of it borrows the cell to the end of the Rust statement. In `step(n)`,
//! where `step` assigns `n`, the write then finds the cell borrowed. Those
//! reads have to be over before the call starts.
//!
//! A closure writes a captured variable by assigning it, by storing through it,
//! or by changing a map, a set or a record in place: each takes the cell
//! mutably. A list is changed through its own handle and leaves the cell alone.
//!
//! A record's fields are in a cell too, one for all names of the object, so a
//! statement that reads `w.n` while it may store into the same object has the
//! same trouble ([`super::record_stores`]).

use std::collections::{HashMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Symbol, Type, TypeId};

use super::record_stores::objects;
use super::{Analysis, BodyFacts, HazardRoute, Site, for_each_site, site_value};
use crate::{BodyKey, LocalId, Mir, Operand, Place, Read, Rvalue, Statement, Terminator};

/// One statement that reads captured variables, or fields of records, which it
/// or the code it runs may write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedReads {
    /// The body holding the statement.
    pub body: BodyKey,
    /// The block, by position, and the statement in it; `u32::MAX` is the
    /// terminator.
    pub site: Site,
    /// The variables read.
    pub locals: Vec<LocalId>,
    /// The record fields read.
    pub fields: Vec<RecordRead>,
}

/// A read of a field of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecordRead {
    /// The local the record is read through.
    pub base: LocalId,
    /// The declared type of that local.
    pub record: TypeId,
    /// The field.
    pub field: Symbol,
}

/// Every statement of `mir` that reads a captured variable some closure writes
/// while it runs a closure, or a field of a record while the same object may be
/// stored into.
#[must_use]
pub fn captured_reads(mir: &Mir) -> Vec<CapturedReads> {
    let written = written_captures(mir);
    let mut analysis = Analysis::new(mir);
    let all = analysis.every_store();
    if written.is_empty() && all.is_empty() {
        return Vec::new();
    }
    analysis.solve_effects();
    let objects = objects(mir);
    let mut found = Vec::new();
    for body in &analysis.bodies {
        for_each_site(body.blocks, |site, statement, terminator| {
            let mut locals = written_reads(body, &written, statement, terminator);
            if !locals.is_empty() && !analysis.runs_a_closure(body, statement, terminator) {
                locals.clear();
            }
            let mut fields = analysis.record_reads(body, statement, terminator);
            if !fields.is_empty() {
                let called = analysis.stores_of_called_code(body, statement, terminator, &all);
                let own = analysis.own_store(body, statement, terminator);
                fields.retain(|(read, record)| {
                    // Codegen reads the value first where a statement stores
                    // through the name it reads (`v.n = v.n + 1`).
                    called.may_reach(*record, &objects)
                        || (own.through != Some(read.base)
                            && own.stores.may_reach(*record, &objects))
                });
            }
            if !locals.is_empty() || !fields.is_empty() {
                found.push(CapturedReads {
                    body: body.key,
                    site,
                    locals,
                    fields: fields.into_iter().map(|(read, _)| read).collect(),
                });
            }
        });
    }
    found
}

impl Analysis<'_> {
    /// The fields of records this statement or terminator reads, each with the
    /// name of its record's type.
    fn record_reads(
        &self,
        body: &BodyFacts<'_>,
        statement: Option<&Statement>,
        terminator: Option<&Terminator>,
    ) -> Vec<(RecordRead, Symbol)> {
        let mut reads = Vec::new();
        let mut visit = |operand: &Operand| {
            let (Operand::Copy(Place::Field { base, field })
            | Operand::Move(Place::Field { base, field })) = operand
            else {
                return;
            };
            let Some(record) = body.local_ty(*base) else {
                return;
            };
            let held = peel_optional(&self.mir.types, record).0;
            if let Some(Type::Class { name, .. }) = self.mir.types.get(held)
                && (self.mir.has_class(*name) || self.mir.has_interface(*name))
            {
                let read = RecordRead {
                    base: *base,
                    record,
                    field: *field,
                };
                reads.push((read, *name));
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

    /// Whether one statement or terminator of `body` may call a closure.
    fn runs_a_closure(
        &self,
        body: &BodyFacts<'_>,
        statement: Option<&Statement>,
        terminator: Option<&Terminator>,
    ) -> bool {
        let effect = self.site_effect(super::Frame::root(body), statement, terminator);
        effect.calls_closure
            || !effect.inv_params.is_empty()
            || !effect.inv_captures.is_empty()
            || effect.top.contains(&HazardRoute::Dynamic)
    }
}

/// The variables of `written` this statement reads.
fn written_reads(
    body: &BodyFacts<'_>,
    written: &HashSet<(BodyKey, LocalId)>,
    statement: Option<&Statement>,
    terminator: Option<&Terminator>,
) -> Vec<LocalId> {
    let mut locals = Vec::new();
    let mut visit = |operand: &Operand| {
        if let Some(local) = operand_base(operand)
            && written.contains(&(body.key, local))
            && !locals.contains(&local)
        {
            locals.push(local);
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
    locals
}

/// The local `operand` reads, whole or through a projection.
#[must_use]
pub const fn operand_base(operand: &Operand) -> Option<LocalId> {
    match operand {
        Operand::Copy(place) | Operand::Move(place) => match place {
            Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. } => Some(*local),
            Place::Global { .. } => None,
        },
        Operand::Const(_) => None,
    }
}

/// Every name, in every body, of the variables some closure writes: the local
/// of the body that declares the variable and the local of each closure that
/// captures it.
fn written_captures(mir: &Mir) -> HashSet<(BodyKey, LocalId)> {
    let mut written: HashSet<(BodyKey, LocalId)> = HashSet::new();
    for closure in &mir.closures {
        let targets: HashSet<LocalId> = closure
            .captures
            .iter()
            .filter_map(|capture| capture.target_local)
            .collect();
        let is_list = |local: LocalId| {
            closure
                .locals
                .get(local.index())
                .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::List(_))))
        };
        let mut note = |local: Option<LocalId>| {
            if let Some(target) = local.filter(|target| targets.contains(target)) {
                written.insert((BodyKey::Closure(closure.id), target));
            }
        };
        for_each_site(&closure.blocks, |_, statement, terminator| {
            note(statement.and_then(Statement::defs));
            note(terminator.and_then(Terminator::defs));
            note(
                statement
                    .and_then(stored_through)
                    .filter(|base| !is_list(*base)),
            );
            note(
                site_value(statement, terminator)
                    .and_then(Rvalue::mutated_receiver)
                    .and_then(operand_base)
                    .filter(|base| !is_list(*base)),
            );
        });
    }
    let creators = closure_creators(mir);
    loop {
        let before = written.len();
        for closure in &mir.closures {
            let Some(creator) = creators.get(&BodyKey::Closure(closure.id)) else {
                continue;
            };
            for capture in &closure.captures {
                let Some(target) = capture.target_local else {
                    continue;
                };
                let inside = (BodyKey::Closure(closure.id), target);
                let outside = (*creator, capture.source_local);
                if written.contains(&inside) || written.contains(&outside) {
                    written.insert(inside);
                    written.insert(outside);
                }
            }
        }
        if written.len() == before {
            return written;
        }
    }
}

/// The local `statement` stores a field or an element into.
const fn stored_through(statement: &Statement) -> Option<LocalId> {
    match statement {
        Statement::AssignPlace {
            place: Place::Field { base, .. } | Place::Index { base, .. },
            ..
        }
        | Statement::DictEntryUpdate { base, .. } => Some(*base),
        Statement::Assign { .. } | Statement::AssignPlace { .. } | Statement::StorageLive(_) => {
            None
        }
    }
}

/// The body that builds each closure.
fn closure_creators(mir: &Mir) -> HashMap<BodyKey, BodyKey> {
    let functions = mir
        .functions
        .iter()
        .map(|function| (BodyKey::Function(function.id), &function.blocks));
    let closures = mir
        .closures
        .iter()
        .map(|closure| (BodyKey::Closure(closure.id), &closure.blocks));
    let mut creators = HashMap::new();
    for (key, blocks) in functions.chain(closures) {
        for_each_site(blocks, |_, statement, terminator| {
            if let Some(Rvalue::Closure { id, .. }) = site_value(statement, terminator) {
                creators.insert(BodyKey::Closure(*id), key);
            }
        });
    }
    creators
}
