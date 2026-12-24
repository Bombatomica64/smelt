//! Removal of an `undefined` store nothing can read.
//!
//! `let x;` gives `x` the value `undefined`, which lowering writes as a store
//! where the declaration stands. When every path assigns `x` before reading it
//! (`let x; if (c) { x = 1 } else { x = 2 }`) the store is never seen, and a
//! hand port writes the declaration alone: `let x;`. With the store left in,
//! the backend declares the local with a value of its type that means nothing
//! (`let mut x: f64 = f64::NAN;`).
//!
//! # Correctness
//!
//! A store `x = undefined` is removed only when both hold:
//!
//! * `x` is dead right after it: backward liveness over the CFG, with the
//!   unwind edges of calls and the `throw`/`return` edges of a `yield`. A
//!   closure capturing `x` counts as a read of it.
//! * No closure that shares `x` can exist when the store runs. A closure body
//!   reads `x` whenever it is called, which liveness of this body does not
//!   see; so a store a construction capturing `x` can reach is kept, and so is
//!   every store to a closure's own captures, whose readers are outside its
//!   body.
//!
//! A [`LocalInit::MaybeUnbound`] local is left alone: there the store is what
//! ends the binding's dead zone.
//!
//! The value stored is a constant, so removing the store removes no effect.
//!
//! # The definitions left
//!
//! The store was the binding's [`Statement::Assign`], the statement that brings
//! a local into being; the source's assignments to it are
//! [`Statement::AssignPlace`]s, writes to a local that exists. With the store
//! gone they are its definitions, so they become `Assign`s: the same write to
//! the same local, in the form that says so.

use std::collections::HashSet;

use super::Pass;
use crate::flow_graph::liveness::{Liveness, Point};
use crate::{
    BasicBlock, BlockId, Constant, LocalDecl, LocalId, LocalInit, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// Removes `x = undefined` where `x` is assigned again before any read.
#[derive(Debug, Default)]
pub struct OverwrittenUndefined;

impl Pass for OverwrittenUndefined {
    /// Applies the pass to `mir`, returning true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        let none = HashSet::new();
        let mut changed = false;
        for function in &mut mir.functions {
            changed |= run_body(&function.locals, &mut function.blocks, &none);
        }
        for closure in &mut mir.closures {
            let captured = closure
                .captures
                .iter()
                .filter_map(|capture| capture.target_local)
                .collect();
            changed |= run_body(&closure.locals, &mut closure.blocks, &captured);
        }
        changed
    }
}

/// Where a statement stands: its block's position and its index in the block.
type Site = (usize, usize);

/// Removes the unread `undefined` stores of one body. `captured` are the
/// locals a closure body shares with the body that built it.
fn run_body(locals: &[LocalDecl], blocks: &mut [BasicBlock], captured: &HashSet<LocalId>) -> bool {
    let removable = |local: LocalId| {
        !captured.contains(&local)
            && locals
                .get(local.index())
                .is_some_and(|decl| decl.init != LocalInit::MaybeUnbound)
    };
    let has_store = blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(undefined_store)
        .any(removable);
    if !has_store {
        return false;
    }
    let liveness = Liveness::of(blocks, locals.len());
    let mut unread: Vec<(Site, LocalId)> = Vec::new();
    for (position, block) in blocks.iter_mut().enumerate() {
        liveness.walk_back(block, |point, live| {
            if let Point::Statement(index, statement) = point
                && let Some(local) = undefined_store(statement)
                && removable(local)
                && !live.contains(local)
            {
                unread.push(((position, index), local));
            }
        });
    }
    // Read off the unmodified body. Removing a store of a dead local makes no
    // other local live, so the verdicts stay true as the stores go.
    let mut dead: HashSet<Site> = HashSet::new();
    let mut undeclared: HashSet<LocalId> = HashSet::new();
    for ((position, index), local) in unread {
        if !capture_reaches(blocks, local, position, index) {
            dead.insert((position, index));
            undeclared.insert(local);
        }
    }
    for (position, block) in blocks.iter_mut().enumerate() {
        let mut index = 0_usize;
        block.statements.retain(|_| {
            let kept = !dead.contains(&(position, index));
            index = index.saturating_add(1);
            kept
        });
        for statement in &mut block.statements {
            if let Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } = statement
                && undeclared.contains(dest)
            {
                *statement = Statement::Assign {
                    dest: *dest,
                    value: value.clone(),
                };
            }
        }
    }
    !dead.is_empty()
}

/// The local `statement` sets to the constant `undefined`.
const fn undefined_store(statement: &Statement) -> Option<LocalId> {
    if let Statement::Assign {
        dest,
        value: Rvalue::Use(Operand::Const(Constant::Undefined)),
    } = statement
    {
        Some(*dest)
    } else {
        None
    }
}

/// Whether a closure capturing `local` may have been built when the statement
/// at `index` of block `position` runs.
fn capture_reaches(blocks: &[BasicBlock], local: LocalId, position: usize, index: usize) -> bool {
    let shares = |statement: &Statement| {
        matches!(statement.value(), Some(Rvalue::Closure { captures, .. })
            if captures.iter().any(|operand| operand.local() == Some(local)))
    };
    let Some(target) = blocks.get(position).map(|block| block.id) else {
        return true;
    };
    blocks.iter().enumerate().any(|(at, block)| {
        block
            .statements
            .iter()
            .enumerate()
            .any(|(site, statement)| {
                shares(statement)
                    && ((at == position && site < index) || leads_to(blocks, block.id, target))
            })
    })
}

/// Whether some path of at least one edge goes from the block `from` to the
/// block `to`.
fn leads_to(blocks: &[BasicBlock], from: BlockId, to: BlockId) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![from];
    while let Some(id) = pending.pop() {
        let Some(block) = blocks.iter().find(|block| block.id == id) else {
            continue;
        };
        let yielded = block
            .statements
            .iter()
            .flat_map(crate::definite_assignment::yield_edges)
            .map(|edge| edge.target);
        let jumps = block
            .terminator
            .iter()
            .flat_map(Terminator::edges)
            .map(|edge| edge.target);
        for next in yielded.chain(jumps) {
            if next == to {
                return true;
            }
            if seen.insert(next) {
                pending.push(next);
            }
        }
    }
    false
}

#[cfg(test)]
mod tests;
