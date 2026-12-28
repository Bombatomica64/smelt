//! The temporaries that stand for `null` or `undefined` in a body.

use std::collections::HashMap;
use std::hash::BuildHasher;

use crate::{
    BasicBlock, Constant, LocalDecl, LocalId, LocalKind, Operand, Place, Rvalue, Statement,
    Terminator,
};

/// Which absent value a comparison tests for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Absent {
    /// `null`.
    Null,
    /// `undefined`.
    Undefined,
}

/// The temporaries of a body that only ever hold an absent value: exactly
/// one definition in the whole body, and that definition is the `null` or
/// `undefined` constant. This is what a lowered `x === undefined` compares
/// against (`%1 = undefined; %2 = copy %0 == move %1`).
///
/// A parameter or a user binding never qualifies (a caller, or a later
/// assignment through a closure, can give it a real value), and neither does
/// a temporary joined from two branches.
#[must_use]
pub fn absent_only_locals(locals: &[LocalDecl], blocks: &[BasicBlock]) -> HashMap<LocalId, Absent> {
    let mut definitions: HashMap<LocalId, usize> = HashMap::new();
    let mut absent: HashMap<LocalId, Absent> = HashMap::new();
    for block in blocks {
        for statement in &block.statements {
            let Some(dest) = statement.defs() else {
                continue;
            };
            let count = definitions.entry(dest).or_default();
            *count = count.saturating_add(1);
            if let Statement::Assign {
                value: Rvalue::Use(Operand::Const(constant)),
                ..
            } = statement
            {
                if matches!(constant, Constant::None) {
                    absent.insert(dest, Absent::Null);
                } else if matches!(constant, Constant::Undefined) {
                    absent.insert(dest, Absent::Undefined);
                }
            }
        }
        if let Some(dest) = block.terminator.as_ref().and_then(Terminator::defs) {
            let count = definitions.entry(dest).or_default();
            *count = count.saturating_add(1);
        }
    }
    absent.retain(|local, _| {
        definitions.get(local) == Some(&1)
            && locals
                .get(local.index())
                .is_some_and(|decl| matches!(decl.kind, LocalKind::Temp))
    });
    absent
}

/// The absent value `operand` is: a `null`/`undefined` constant, or a
/// temporary that only ever holds one (`absent_locals`, from
/// [`absent_only_locals`]).
#[must_use]
pub fn operand_absence(
    operand: &Operand,
    absent_locals: &HashMap<LocalId, Absent, impl BuildHasher>,
) -> Option<Absent> {
    if matches!(operand, Operand::Const(Constant::None)) {
        return Some(Absent::Null);
    }
    if matches!(operand, Operand::Const(Constant::Undefined)) {
        return Some(Absent::Undefined);
    }
    if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = operand {
        return absent_locals.get(local).copied();
    }
    None
}
