//! Check a value that may be absent once, at its first use as an object.
//!
//! JavaScript throws at each use of an absent value as an object, so lowering
//! checks every one ([`Rvalue::PresentValue`]). Past the first, the value is
//! there, and a hand-written port uses the one it checked:
//!
//! ```ts
//! function area(p: Size) {   // p: Option<Size>
//!   return p.w * p.h;        // let p = p.unwrap_or_else(..); p.w * p.h
//! }
//! ```
//!
//! A check of a local becomes the temporary of an earlier check of it that
//! every way there goes through.
//!
//! Requirements. Behaviour: the local holds one value for as long as it is
//! read (a parameter nothing assigns, or a local with one assignment, that no
//! closure writes), so both checks find the same value; and the earlier check
//! completed, so a check it cannot vouch for, behind a `catch` that runs when it
//! throws, stays. Types: both temporaries have one type.

use std::collections::{HashMap, HashSet};

use super::Pass;
use super::proven_unwrap::{Dominators, rename_reads, successors};
use super::shared_locals::SharedLocals;
use crate::{
    BlockId, LocalId, LocalInit, LocalKind, Mir, MirBody, Rvalue, Statement, Terminator,
};

/// See the module docs. Runs once, before the fixpoint passes.
#[derive(Debug, Default)]
pub struct PresentOnce;

impl Pass for PresentOnce {
    fn run(&self, mir: &mut Mir) -> bool {
        let shared = SharedLocals::of(mir);
        let none = HashSet::new();
        let functions: Vec<_> = mir
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| {
                repeated(
                    function.as_mir_body(),
                    shared.of_function(index).unwrap_or(&none),
                )
            })
            .collect();
        let closures: Vec<_> = mir
            .closures
            .iter()
            .enumerate()
            .map(|(index, closure)| {
                repeated(
                    closure.as_mir_body(),
                    shared.of_closure(index).unwrap_or(&none),
                )
            })
            .collect();
        let mut changed = false;
        for (function, aliases) in mir.functions.iter_mut().zip(functions) {
            changed |= apply(&mut function.blocks, aliases);
        }
        for (closure, aliases) in mir.closures.iter_mut().zip(closures) {
            changed |= apply(&mut closure.blocks, aliases);
        }
        changed
    }
}

/// A check of a local: where it is, and the temporary it gives.
#[derive(Clone, Copy)]
struct Check {
    /// Its block.
    block: BlockId,
    /// Its place in the block.
    at: usize,
    /// The local that takes the present value.
    temp: LocalId,
}

/// The temporaries of the repeated checks of `body`, each with that of the check
/// it repeats.
fn repeated(body: MirBody<'_>, shared: &HashSet<LocalId>) -> HashMap<LocalId, LocalId> {
    let view = body.view();
    let mut checks: HashMap<LocalId, Vec<Check>> = HashMap::new();
    for block in body.blocks {
        for (at, statement) in block.statements.iter().enumerate() {
            if let Statement::Assign {
                dest,
                value: Rvalue::PresentValue { value, .. },
            } = statement
                && let Some(local) = value.local()
            {
                checks.entry(local).or_default().push(Check {
                    block: block.id,
                    at,
                    temp: *dest,
                });
            }
        }
    }
    checks.retain(|local, found| found.len() > 1 && !shared.contains(local));
    if checks.is_empty() {
        return HashMap::new();
    }
    let counts = view.assignment_counts();
    let once = |local: LocalId, declared: usize| counts.get(&local).copied().unwrap_or(0) == declared;
    let dominators = Dominators::of(body);
    let mut aliases = HashMap::new();
    for (local, mut found) in checks {
        let steady = view.local_decl(local).is_some_and(|decl| {
            decl.init == LocalInit::Definite
                && once(local, usize::from(!matches!(decl.kind, LocalKind::Param { .. })))
        });
        if !steady {
            continue;
        }
        found.retain(|check| view.is_temp(check.temp) && once(check.temp, 1));
        found.sort_by_key(|check| (dominators.position(check.block), check.at));
        let mut first: Vec<Check> = Vec::new();
        for check in found {
            let earlier = first.iter().find(|earlier| {
                same_type(body, earlier.temp, check.temp)
                    && if earlier.block == check.block {
                        earlier.at < check.at
                    } else {
                        dominators.dominates(earlier.block, check.block)
                            && !behind_a_catch(body, earlier.block, check.block)
                    }
            });
            match earlier {
                Some(earlier) => {
                    aliases.insert(check.temp, earlier.temp);
                }
                None => first.push(check),
            }
        }
    }
    aliases
}

/// Whether two locals have one type.
fn same_type(body: MirBody<'_>, one: LocalId, other: LocalId) -> bool {
    let ty = |local| body.view().local_decl(local).map(|decl| decl.ty);
    ty(one) == ty(other)
}

/// Whether control can reach `to` through a `catch` that `from` can reach: such
/// a handler may run because the check in `from` threw.
fn behind_a_catch(body: MirBody<'_>, from: BlockId, to: BlockId) -> bool {
    let handlers = reachable(body, vec![from])
        .into_iter()
        .filter_map(|id| body.blocks.get(id.index())?.terminator.as_ref())
        .filter_map(|terminator| match terminator {
            Terminator::Call { unwind, .. } | Terminator::Await { unwind, .. } => {
                unwind.as_ref().map(|handler| handler.catch_block)
            }
            _ => None,
        })
        .collect();
    reachable(body, handlers).contains(&to)
}

/// The blocks control can enter from `starts`, themselves included.
fn reachable(body: MirBody<'_>, starts: Vec<BlockId>) -> HashSet<BlockId> {
    let mut seen: HashSet<BlockId> = starts.iter().copied().collect();
    let mut pending = starts;
    while let Some(id) = pending.pop() {
        for next in successors(body.blocks, id) {
            if seen.insert(next) {
                pending.push(next);
            }
        }
    }
    seen
}

/// Removes the repeated checks and reads the earlier temporaries instead; true
/// when there were any.
fn apply(blocks: &mut [crate::BasicBlock], mut aliases: HashMap<LocalId, LocalId>) -> bool {
    if aliases.is_empty() {
        return false;
    }
    for block in blocks.iter_mut() {
        block.statements.retain(|statement| {
            !statement
                .defs()
                .is_some_and(|dest| aliases.contains_key(&dest))
        });
    }
    // The kept temporary's last use is no longer the one lowering marked.
    let kept: Vec<LocalId> = aliases.values().copied().collect();
    aliases.extend(kept.into_iter().map(|temp| (temp, temp)));
    rename_reads(blocks, &aliases);
    true
}
