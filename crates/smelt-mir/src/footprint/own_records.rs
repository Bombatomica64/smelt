//! The records keyed by name that only one variable names.
//!
//! An object of an interface can be seen as a record keyed by name,
//! `row as unknown as Record<string, number>`, and a write to an entry of that one
//! writes a field of the object. So entries and fields are not told apart, except
//! for the record of a variable like this one:
//!
//! ```text
//! const totals: Record<string, number> = {};
//! for (const row of rows.filter((it) => it.qty > 0)) totals[row.sku] = row.qty;
//! return totals;
//! ```
//!
//! It is made where the variable is, and nobody else has a name for it while the
//! variable is in use: the code only reads and writes its entries, asks for its keys,
//! prints it, or has closures do so. It may be returned, which is the end of the
//! variable, unless a closure that is more than the callback of a list method has it.

use std::collections::{HashMap, HashSet};

use smelt_hir::Type;

use super::{Variable, declared, only_value};
use crate::{
    BasicBlock, BodyOwner, BuiltinFn, Callee, LocalId, Mir, MirBody, Operand, Place, Rvalue,
    Terminator,
};

/// The variables of `mir` that are the only name of a record keyed by name.
pub(super) fn of(mir: &Mir, creators: &HashMap<BodyOwner, BodyOwner>) -> HashSet<Variable> {
    let mut found: HashSet<Variable> = HashSet::new();
    for body in mir.bodies() {
        let single = body.view().single_use_temps();
        let made = made_records(mir, body, &single);
        found.extend(made.map(|local| (body.owner, local)));
    }
    if found.is_empty() {
        return found;
    }
    let (mut named, mut kept, mut returned) = (HashSet::new(), HashSet::new(), HashSet::new());
    for body in mir.bodies() {
        let called = callbacks(body);
        let name = |operand: &Operand, into: &mut HashSet<Variable>| {
            if let Some(local) = operand.local() {
                into.insert(declared(mir, creators, (body.owner, local)));
            }
        };
        for block in body.blocks {
            for statement in &block.statements {
                let Some(value) = statement.value() else {
                    continue;
                };
                if let Rvalue::Closure { captures, .. } = value {
                    if statement.defs().is_none_or(|it| !called.contains(&it)) {
                        for captured in captures {
                            name(captured, &mut kept);
                        }
                    }
                } else {
                    let whole = record_of(value);
                    value.reads(|operand| {
                        if !whole.is_some_and(|it| std::ptr::eq(it, operand)) {
                            name(operand, &mut named);
                        }
                    });
                }
            }
            match &block.terminator {
                Some(Terminator::Return(answer)) => name(answer, &mut returned),
                Some(
                    Terminator::Call {
                        callee: Callee::Builtin(BuiltinFn::ConsoleLog { .. }),
                        ..
                    }
                    | Terminator::Switch { .. },
                )
                | None => {}
                Some(terminator) => terminator.reads(|operand| name(operand, &mut named)),
            }
        }
    }
    found.retain(|it| !named.contains(it) && (!kept.contains(it) || !returned.contains(it)));
    found
}

/// The variables of `body` that are given one value, a new record. The literal is often
/// a temporary first, one of `single`.
fn made_records<'a>(
    mir: &'a Mir,
    body: MirBody<'a>,
    single: &'a HashSet<LocalId>,
) -> impl Iterator<Item = LocalId> + 'a {
    let locals = (0..body.locals.len()).filter_map(|at| u32::try_from(at).ok().map(LocalId));
    locals.filter(move |local| {
        let is_record = body
            .local_decl(*local)
            .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::Dict(..))));
        is_record
            && match only_value(body, *local) {
                Some(Rvalue::Dict(_)) => !single.contains(local),
                Some(Rvalue::Use(
                    Operand::Copy(Place::Local(made)) | Operand::Move(Place::Local(made)),
                )) => {
                    single.contains(made)
                        && matches!(only_value(body, *made), Some(Rvalue::Dict(_)))
                }
                _ => false,
            }
    })
}

/// The temporaries of `body` that are only the callback of a list method.
fn callbacks(body: MirBody<'_>) -> HashSet<LocalId> {
    let single = body.view().single_use_temps();
    let values = body.blocks.iter().flat_map(BasicBlock::values);
    let called = values.filter_map(|value| {
        if let Rvalue::ListCallback { callback, .. } | Rvalue::ListReduce { callback, .. } = value {
            callback.local()
        } else {
            None
        }
    });
    called.filter(|local| single.contains(local)).collect()
}

/// The record that `value` only looks into, or takes an entry of.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "an allowlist: any other operation may give the record another name"
)]
const fn record_of(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::DictContainsKey { dict, .. }
        | Rvalue::DictGet { dict, .. }
        | Rvalue::DictProjection { dict, .. }
        | Rvalue::DictRemoveKey { dict, .. } => Some(dict),
        Rvalue::OptionalIndex { receiver, .. } => Some(receiver),
        _ => None,
    }
}
