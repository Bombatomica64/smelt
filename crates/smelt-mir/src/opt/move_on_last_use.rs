//! Move-on-last-use optimization.
//!
//! Source languages (TypeScript / Python) have reference semantics and a
//! garbage collector, so HIR-to-MIR lowering reads every value through
//! [`Operand::Copy`], which codegen turns into a defensive `.clone()`. A human
//! porting the same code to Rust would instead *move* a value at its final use.
//! This pass performs that transformation: it rewrites
//! `Operand::Copy(Place::Local(x))` into `Operand::Move` wherever `x` is
//! provably dead immediately afterwards.
//!
//! The Rust compiler cannot recover this for us — once codegen has emitted a
//! `.clone()`, the allocation is committed. Performing the move here removes
//! real `String`/`Vec`/struct allocations and, as a side effect, clears the
//! no-op clones on `Copy` types that would otherwise be clippy noise.
//!
//! # Correctness
//!
//! A use of local `x` is rewritten to a move only when every guard holds:
//!
//! * The operand is a bare [`Place::Local`]. Moving out of a `Field` or `Index`
//!   place is rejected by Rust (`cannot move out of ...`), so those keep their
//!   `Copy`.
//! * `x` is dead in the live-out set at that program point (real backward
//!   liveness over the CFG, so loop back-edges keep loop-carried values alive).
//! * `x` is read exactly once in the containing statement/terminator. This
//!   sidesteps within-statement use ordering (e.g. `x + x`) conservatively.
//! * `x` is convertible: not captured by any closure (a by-reference capture
//!   keeps the local live past its textual use). A parameter is convertible
//!   like any local: whether its Rust binding is the value or a borrow of it
//!   (`&self`, `&T`, `&mut T`) is the emitter's ABI decision, and the emitter
//!   copies a move out of a borrowed binding.
//!   In a closure body, a capture target is not convertible either: it is the
//!   closure's environment, which outlives one call (the next call reads it
//!   again), so no read of it inside one call is ever its last.
//!
//! Function bodies and closure bodies run the same analysis: a closure body is
//! an ordinary CFG whose locals are fresh per call, except its captures.
//!
//! These guards are intentionally conservative; later passes relax them.
//!
//! # Index keys
//!
//! The key of an element read or write (`record[key]`) is a read like any
//! other, but the passes that pair a read of an entry with its write compare the
//! two keys, and only the second would be a move. So the pass leaves keys alone
//! until those have run: [`MoveOnLastUse::settled`] runs once after them, and
//! also moves the reads that [`super::CapturedOperands`] adds.
//!
//! The same liveness answers which assignments nothing reads, so the pass also
//! drops those: see [`super::unread_value`].

use smelt_hir::TypeId;

use crate::flow_graph::LocalSet;
use crate::flow_graph::liveness::{Liveness, Point, private_locals};
use crate::{BasicBlock, GlobalProjection, LocalId, Mir, Operand, Place, Read, ReadMut};

use super::Pass;
use super::unread_value::{Effects, StoredFields, drop_unread};

/// Rewrites the last `Copy` use of an owned local into a `Move`, and drops the
/// assignments nothing reads.
#[derive(Debug, Default)]
pub struct MoveOnLastUse {
    /// Whether index keys move too: see the module docs.
    keys: bool,
}

impl MoveOnLastUse {
    /// The pass for a program no other pass will rewrite.
    pub(super) const fn settled() -> Self {
        Self { keys: true }
    }
}

impl Pass for MoveOnLastUse {
    /// Applies the pass to `mir`, returning true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        let Mir {
            functions,
            closures,
            classes,
            accessor_fields,
            types,
            symbols,
            ..
        } = mir;
        let fields = StoredFields::of(classes, accessor_fields);
        let capture_types: Vec<Vec<TypeId>> = closures
            .iter()
            .map(|closure| closure.captures.iter().map(|capture| capture.ty).collect())
            .collect();
        let mut changed = false;
        for function in functions {
            let effects = Effects {
                types,
                symbols,
                captures: &capture_types,
                fields: &fields,
                locals: &function.locals,
                language: function.language,
            };
            changed |= run_body(&mut function.blocks, &effects, &[], self.keys);
        }
        for closure in closures {
            let captures: Vec<LocalId> = closure
                .captures
                .iter()
                .filter_map(|capture| capture.target_local)
                .collect();
            let effects = Effects {
                types,
                symbols,
                captures: &capture_types,
                fields: &fields,
                locals: &closure.locals,
                language: closure.language,
            };
            changed |= run_body(&mut closure.blocks, &effects, &captures, self.keys);
        }
        changed
    }
}

/// Apply the pass to one function or closure body. `captures` are the body's
/// locals whose storage outlives the body: they never move, and something else
/// can read them. `keys` says whether index keys move. Returns true if modified.
fn run_body(
    blocks: &mut [BasicBlock],
    effects: &Effects<'_>,
    captures: &[LocalId],
    keys: bool,
) -> bool {
    let local_count = effects.locals.len();
    let mut changed = false;
    loop {
        let private = private_locals(blocks, local_count, captures);
        let liveness = Liveness::of(blocks, local_count);
        let mut holds_unread = false;
        for block in blocks.iter_mut() {
            // A move reads what the copy read, so the liveness still holds.
            liveness.walk_back(block, |point, live| match point {
                Point::Terminator(terminator) => {
                    let mut last = LastUses::new(live, &private, keys);
                    terminator.reads(|operand| last.offer(operand));
                    terminator.read_locals(|local| last.count(local));
                    terminator.reads_mut(|operand| changed |= last.rewrite(operand));
                }
                Point::Statement(_, statement) => {
                    if let (Some(dest), Some(value)) = (statement.defs(), statement.value()) {
                        holds_unread |= private.contains(dest)
                            && !live.contains(dest)
                            && effects.none(dest, value);
                    }
                    let mut last = LastUses::new(live, &private, keys);
                    if keys {
                        statement.reads(|read| {
                            if let Read::Operand(operand) = read {
                                last.offer(operand);
                            }
                        });
                    } else if let Some(value) = statement.value() {
                        value.reads(|operand| last.offer(operand));
                    }
                    statement.read_locals(|local| last.count(local));
                    statement.reads_mut(|read| {
                        if let ReadMut::Operand(operand) = read {
                            changed |= last.rewrite(operand);
                        }
                    });
                }
            });
        }
        if !holds_unread || !drop_unread(blocks, effects, &liveness, &private) {
            return changed;
        }
        // Without them, other reads can be the last.
        changed = true;
    }
}

/// The operands of one statement or terminator that can move.
///
/// `Switch`/`Match` scrutinees can move on last use: the Rust emitter's
/// structured-loop reconstruction accepts both `switch copy %local` and
/// `switch move %local` headers, and re-emits the condition via an explicit
/// `Copy` when generating the loop.
struct LastUses<'a> {
    /// What is live after it.
    live: &'a LocalSet,
    /// The locals only this body reads.
    private: &'a LocalSet,
    /// Whether index keys move.
    keys: bool,
    /// The locals copied here for the last time, with how often it reads each.
    candidates: Vec<(LocalId, usize)>,
}

impl<'a> LastUses<'a> {
    /// No operand yet.
    const fn new(live: &'a LocalSet, private: &'a LocalSet, keys: bool) -> Self {
        Self {
            live,
            private,
            keys,
            candidates: Vec::new(),
        }
    }

    /// Notes the local `operand` or its index key copies, if nothing reads it
    /// later.
    fn offer(&mut self, operand: &Operand) {
        if self.keys
            && let Some(key) = index_key(operand)
        {
            self.offer(key);
        }
        if let Operand::Copy(Place::Local(local)) = operand
            && self.private.contains(*local)
            && !self.live.contains(*local)
            && !self.candidates.iter().any(|(other, _)| other == local)
        {
            self.candidates.push((*local, 0));
        }
    }

    /// Counts one read of `local`, through any projection.
    fn count(&mut self, local: LocalId) {
        for (candidate, reads) in &mut self.candidates {
            if *candidate == local {
                *reads = reads.saturating_add(1);
            }
        }
    }

    /// Turns `operand` or its index key into a move if it is the only read of
    /// its local here.
    fn rewrite(&self, operand: &mut Operand) -> bool {
        let Operand::Copy(Place::Local(local)) = operand else {
            return self.keys && index_key_mut(operand).is_some_and(|key| self.rewrite(key));
        };
        let target = *local;
        let moves = self.candidates.contains(&(target, 1));
        if moves {
            *operand = Operand::Move(Place::Local(target));
        }
        moves
    }
}

/// The key `operand` reads an element at.
fn index_key(operand: &Operand) -> Option<&Operand> {
    match operand {
        Operand::Copy(place) | Operand::Move(place) => match place {
            Place::Index { index, .. }
            | Place::Global {
                projection: GlobalProjection::Index { index, .. },
                ..
            } => Some(index),
            Place::Local(_) | Place::Field { .. } | Place::Global { .. } => None,
        },
        Operand::Const(_) => None,
    }
}

/// [`index_key`], in rewritable form.
fn index_key_mut(operand: &mut Operand) -> Option<&mut Operand> {
    match operand {
        Operand::Copy(place) | Operand::Move(place) => match place {
            Place::Index { index, .. }
            | Place::Global {
                projection: GlobalProjection::Index { index, .. },
                ..
            } => Some(index),
            Place::Local(_) | Place::Field { .. } | Place::Global { .. } => None,
        },
        Operand::Const(_) => None,
    }
}

#[cfg(test)]
mod tests;
