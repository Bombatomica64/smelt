//! The collections of a body that no other code can write.

use std::collections::HashSet;

use crate::list_escape::{ValueUse, rvalue_passed_through_operands, rvalue_value_uses};
use crate::{BasicBlock, Callee, LocalDecl, LocalId, Operand, Rvalue, Statement, Terminator};

/// The locals holding a collection no other code can write: the body builds
/// it (`mints` says which operations do), and only ever reads its elements,
/// changes them or returns it. (An escape analysis asks less: a callee that
/// keeps no handle can still write the collection it is handed.)
///
/// `accesses` names the operand an operation without modelled operand roles
/// only reads or changes the elements of.
pub(super) fn private_values(
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    mints: impl Fn(&Rvalue) -> bool,
    accesses: impl for<'v> Fn(&'v Rvalue) -> Option<&'v Operand>,
) -> HashSet<LocalId> {
    let mut defined: HashSet<LocalId> = HashSet::new();
    let mut shared: HashSet<LocalId> = HashSet::new();
    // `b = a` names one collection twice: what is true of either is true of both.
    let mut aliases: Vec<(LocalId, LocalId)> = Vec::new();
    for block in blocks {
        for statement in &block.statements {
            let value = statement.value();
            if let Some(dest) = statement.defs() {
                defined.insert(dest);
                match value {
                    Some(Rvalue::Use(operand)) if operand.local().is_some() => {}
                    Some(built) if mints(built) => {}
                    _ => {
                        shared.insert(dest);
                    }
                }
            }
            match (statement, value) {
                (Statement::Assign { dest, .. }, Some(Rvalue::Use(operand)))
                    if operand.local().is_some() =>
                {
                    aliases.extend(operand.local().map(|source| (source, *dest)));
                }
                (_, Some(used)) => shared.extend(handed_on(used, accesses(used))),
                (_, None) => {}
            }
        }
        match &block.terminator {
            // An operation that can throw does with its operands what the same
            // operation does as a statement.
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                dest,
                ..
            }) => {
                shared.insert(*dest);
                shared.extend(handed_on(value, accesses(value)));
            }
            Some(terminator @ (Terminator::Call { dest, .. } | Terminator::Await { dest, .. })) => {
                shared.insert(*dest);
                terminator.read_locals(|local| {
                    shared.insert(local);
                });
            }
            _ => {}
        }
    }
    loop {
        let before = shared.len();
        for (source, dest) in &aliases {
            if !defined.contains(source) || shared.contains(source) || shared.contains(dest) {
                shared.extend([*source, *dest]);
            }
        }
        if shared.len() == before {
            break;
        }
    }
    (0..locals.len())
        .filter_map(|index| u32::try_from(index).ok().map(LocalId))
        .filter(|local| defined.contains(local) && !shared.contains(local))
        .collect()
}

/// The locals whose own value `value` hands on: every operand but one it only
/// looks at, or changes without answering it. `accessed` is known to be one.
fn handed_on(value: &Rvalue, accessed: Option<&Operand>) -> Vec<LocalId> {
    let uses = rvalue_value_uses(value);
    let answers_operand = !rvalue_passed_through_operands(value).is_empty();
    let mut handed = Vec::new();
    value.reads(|operand| {
        let kept = accessed.is_some_and(|known| std::ptr::eq(known, operand))
            || uses.iter().any(|(used, usage)| {
                std::ptr::eq(*used, operand)
                    && match usage {
                        ValueUse::Looked => true,
                        ValueUse::Mutated => !answers_operand,
                        ValueUse::Called | ValueUse::Copied | ValueUse::Kept(_) => false,
                    }
            });
        if !kept {
            handed.extend(operand.local());
        }
    });
    handed
}
