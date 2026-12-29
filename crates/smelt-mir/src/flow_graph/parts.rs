//! The fields and tuple items a body reads or writes on their own.
//!
//! A record or a tuple that a variable holds by value is several values. A read
//! of one of them says nothing of the others, so each that is read or written on
//! its own has an entry in the sets of [`super::liveness`], beside the one of the
//! variable, which stands for a read of any of it.

#![expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]

use std::collections::HashMap;

use smelt_hir::Symbol;

use crate::{
    BasicBlock, Callee, Constant, LocalId, Operand, Place, Read, Rvalue, Statement, Terminator,
};

/// What of a variable a read takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// A field of a record.
    Field(Symbol),
    /// An item of a tuple.
    Item(usize),
}

/// What an operation does with an operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// It takes the value.
    Value,
    /// It reads this item of the tuple.
    Item(usize),
    /// It calls the function, as a member of the record it is read from.
    Called,
}

/// The parts of one variable, each with the entry it has in a
/// [`super::LocalSet`]: the first past the body's variables, and on.
type Entries = Vec<(Part, LocalId)>;

/// The parts of a body that have an entry of their own.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    /// By variable.
    entries: HashMap<LocalId, Entries>,
}

impl Parts {
    /// The parts that `blocks` name, of a body of `local_count` variables.
    /// `is_place` says whether a part is only a place in its variable: a read or a
    /// write of it touches nothing else.
    pub(crate) fn of(
        blocks: &[BasicBlock],
        local_count: usize,
        is_place: impl Fn(LocalId, Part) -> bool,
    ) -> Self {
        let mut parts = Self::default();
        let mut next = local_count;
        let mut note = |named: Option<(LocalId, Part)>| {
            let Some((local, part)) = named.filter(|(local, part)| is_place(*local, *part)) else {
                return;
            };
            let known = parts.entries.entry(local).or_default();
            if !known.iter().any(|(other, _)| *other == part)
                && let Ok(entry) = u32::try_from(next)
            {
                known.push((part, LocalId(entry)));
                next = next.saturating_add(1);
            }
        };
        for block in blocks {
            for statement in &block.statements {
                note(assigned(statement));
                visit_statement(statement, |operand, role| {
                    note(operand.place().and_then(|place| named(place, role)));
                });
            }
            if let Some(terminator) = &block.terminator {
                visit_terminator(terminator, |operand, role| {
                    note(operand.place().and_then(|place| named(place, role)));
                });
            }
        }
        parts
    }

    /// Whether the body names no part.
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The parts of `local`, each with its entry.
    fn within(&self, local: LocalId) -> &[(Part, LocalId)] {
        self.entries.get(&local).map_or(&[], Vec::as_slice)
    }

    /// The entry of the part `named`.
    fn entry(&self, (local, part): (LocalId, Part)) -> Option<LocalId> {
        let found = self.within(local).iter().find(|(other, _)| *other == part);
        found.map(|(_, entry)| *entry)
    }

    /// The entry of the part that an operand reads at `place`, if it reads one
    /// that has an entry.
    pub(crate) fn entry_read(&self, place: &Place, role: Role) -> Option<LocalId> {
        self.entry(named(place, role)?)
    }

    /// Visits the entries of all of `local`.
    pub(super) fn whole(&self, local: LocalId, visit: &mut dyn FnMut(LocalId)) {
        visit(local);
        for (_, entry) in self.within(local) {
            visit(*entry);
        }
    }

    /// Visits the entries of what `operand` reads.
    fn read(&self, operand: &Operand, role: Role, visit: &mut dyn FnMut(LocalId)) {
        if let Some(part) = operand.place().and_then(|place| named(place, role))
            && let Some(entry) = self.entry(part)
        {
            visit(part.0);
            visit(entry);
        } else {
            operand.read_locals(&mut |local| self.whole(local, visit));
        }
    }

    /// Visits the entries of what `statement` reads.
    pub(crate) fn read_by_statement(&self, statement: &Statement, visit: &mut dyn FnMut(LocalId)) {
        visit_statement(statement, |operand, role| self.read(operand, role, visit));
        // A write of a part reads nothing of the others.
        let written = assigned(statement).and_then(|part| self.entry(part));
        // A handle put back is the one the place still holds, so the emitter may
        // leave the statement out: the part has to be there.
        let is_put_back = matches!(statement.value(), Some(Rvalue::StoreBack(_)));
        statement.target_reads(|read| match (read, written) {
            (Read::Base(local), Some(entry)) => {
                visit(local);
                if is_put_back {
                    visit(entry);
                }
            }
            (Read::Base(local), None) => self.whole(local, visit),
            (Read::Operand(_), _) => {}
        });
    }

    /// Visits the entries of what `terminator` reads.
    pub(crate) fn read_by_terminator(
        &self,
        terminator: &Terminator,
        visit: &mut dyn FnMut(LocalId),
    ) {
        visit_terminator(terminator, |operand, role| self.read(operand, role, visit));
    }

    /// Visits the entries `statement` writes.
    pub(super) fn written(&self, statement: &Statement, visit: &mut dyn FnMut(LocalId)) {
        if let Some(local) = statement.defs() {
            self.whole(local, visit);
        } else if let Some(entry) = assigned(statement).and_then(|part| self.entry(part)) {
            visit(entry);
        }
    }
}

/// The part that `place` names where it is read as `role`.
fn named(place: &Place, role: Role) -> Option<(LocalId, Part)> {
    match (place, role) {
        (Place::Field { base, field }, Role::Value) => Some((*base, Part::Field(*field))),
        (Place::Index { base, index, .. }, Role::Value) => match index.as_ref() {
            Operand::Const(Constant::Int(item)) => {
                Some((*base, Part::Item(usize::try_from(*item).ok()?)))
            }
            Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => None,
        },
        (Place::Local(tuple), Role::Item(index)) => Some((*tuple, Part::Item(index))),
        _ => None,
    }
}

/// The part that `statement` assigns.
fn assigned(statement: &Statement) -> Option<(LocalId, Part)> {
    if let Statement::AssignPlace { place, .. } = statement {
        named(place, Role::Value)
    } else {
        None
    }
}

/// Visits the operands `statement` reads, each with its role.
fn visit_statement(statement: &Statement, mut visit: impl FnMut(&Operand, Role)) {
    statement.target_reads(|read| {
        if let Read::Operand(operand) = read {
            visit(operand, Role::Value);
        }
    });
    if let Some(value) = statement.value() {
        visit_value(value, visit);
    }
}

/// Visits the operands `terminator` reads, each with its role.
fn visit_terminator(terminator: &Terminator, mut visit: impl FnMut(&Operand, Role)) {
    let Terminator::Call { callee, args, .. } = terminator else {
        terminator.reads(|operand| visit(operand, Role::Value));
        return;
    };
    match callee {
        Callee::Indirect(function) => visit(function, Role::Called),
        Callee::Op(value, _) => visit_value(value, &mut visit),
        Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
    }
    for arg in args {
        visit(arg, Role::Value);
    }
}

/// Visits the operands of `value`, each with its role.
fn visit_value(value: &Rvalue, mut visit: impl FnMut(&Operand, Role)) {
    if let Rvalue::TupleIndex { tuple, index } = value {
        visit(tuple, Role::Item(*index));
    } else if let Rvalue::ClosureCall { callee, args } = value {
        visit(callee, Role::Called);
        for arg in args {
            visit(arg, Role::Value);
        }
    } else {
        value.reads(|operand| visit(operand, Role::Value));
    }
}

/// [`visit_value`], in rewritable form.
fn visit_value_mut(value: &mut Rvalue, mut visit: impl FnMut(&mut Operand, Role)) {
    if let Rvalue::TupleIndex { tuple, index } = value {
        visit(tuple, Role::Item(*index));
    } else if let Rvalue::ClosureCall { callee, args } = value {
        visit(callee, Role::Called);
        for arg in args {
            visit(arg, Role::Value);
        }
    } else {
        value.reads_mut(|operand| visit(operand, Role::Value));
    }
}

/// Visits the operands of the value `statement` stores, in rewritable form.
pub(crate) fn visit_stored_mut(statement: &mut Statement, visit: impl FnMut(&mut Operand, Role)) {
    if let Some(value) = statement.value_mut() {
        visit_value_mut(value, visit);
    }
}

/// Visits the operands `terminator` reads, in rewritable form.
pub(crate) fn visit_terminator_mut(
    terminator: &mut Terminator,
    mut visit: impl FnMut(&mut Operand, Role),
) {
    let Terminator::Call { callee, args, .. } = terminator else {
        terminator.reads_mut(|operand| visit(operand, Role::Value));
        return;
    };
    match callee {
        Callee::Indirect(function) => visit(function, Role::Called),
        Callee::Op(value, _) => visit_value_mut(value, &mut visit),
        Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
    }
    for arg in args {
        visit(arg, Role::Value);
    }
}
