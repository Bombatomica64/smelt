//! Moves of a field or a tuple item at its last use.
//!
//! ```ts
//! for (const [name, parts] of entries) { out.push(join(name, parts)); }
//! ```
//!
//! A hand port takes `name` and `parts` out of the pair, since nothing reads the
//! pair again. So a read of a field of a record, or of an item of a tuple, that
//! nothing reads after it becomes a move, although the rest of the value may
//! still be read. [`super::MoveOnLastUse`] does the same for a whole variable, and
//! runs first.
//!
//! # What a move says
//!
//! `move x.f` says that this body does not read `f` through `x` again before it
//! writes it. In `TupleIndex` a move of the tuple says it of that item alone. As
//! for a variable, whether Rust can take the value out is the emitter's to know: a
//! record behind a handle or a reference keeps its field, and the move is a copy.
//!
//! # Correctness
//!
//! - The field is only a place in the variable ([`Effects::is_field_place`]):
//!   no getter and no setter has the whole record.
//! - Any other read of the variable, a call of a method on it and a call of a
//!   function found in it included, is a read of every part.
//! - The liveness is the one of [`Liveness`], along the edges of an unwinding call
//!   too, with an entry for each part. The variable is private to the body.
//! - The statement reads the part once.

use crate::flow_graph::LocalSet;
use crate::flow_graph::liveness::{Liveness, Point, private_locals};
use crate::flow_graph::parts::{Part, Parts, Role, visit_stored_mut, visit_terminator_mut};
use crate::{BasicBlock, LocalId, Mir, Operand, Place};

use super::Pass;
use super::unread_value::{Effects, for_each_body};

/// Rewrites the last read of a field or a tuple item into a move.
#[derive(Debug, Default)]
pub struct PartOnLastUse;

impl Pass for PartOnLastUse {
    fn run(&self, mir: &mut Mir) -> bool {
        for_each_body(mir, run_body)
    }
}

/// Applies the pass to one body, whose locals `captures` outlive a call of it.
fn run_body(blocks: &mut [BasicBlock], effects: &Effects<'_>, captures: &[LocalId]) -> bool {
    let local_count = effects.locals.len();
    let private = private_locals(blocks, local_count, captures);
    let parts = Parts::of(blocks, local_count, |local, part| {
        private.contains(local)
            && match part {
                Part::Field(field) => effects.is_field_place(local, field),
                Part::Item(_) => effects.is_tuple(local),
            }
    });
    if parts.is_empty() {
        return false;
    }
    let liveness = Liveness::of_parts(blocks, local_count, parts);
    let mut changed = false;
    for block in blocks {
        liveness.walk_back(block, |point, live| {
            let mut reads = Vec::new();
            match point {
                Point::Statement(_, statement) => {
                    let parts = liveness.parts();
                    parts.read_by_statement(statement, &mut |entry| reads.push(entry));
                    visit_stored_mut(statement, |operand, role| {
                        changed |= give_up(operand, role, parts, (live, &reads));
                    });
                }
                Point::Terminator(terminator) => {
                    let parts = liveness.parts();
                    parts.read_by_terminator(terminator, &mut |entry| reads.push(entry));
                    visit_terminator_mut(terminator, |operand, role| {
                        changed |= give_up(operand, role, parts, (live, &reads));
                    });
                }
            }
        });
    }
    changed
}

/// Turns `operand` into a move if it copies a part that is not in `live`, and is
/// the only one of `reads` that takes it.
fn give_up(
    operand: &mut Operand,
    role: Role,
    parts: &Parts,
    (live, reads): (&LocalSet, &[LocalId]),
) -> bool {
    let Operand::Copy(place) = operand else {
        return false;
    };
    let Some(entry) = parts.entry_read(place, role) else {
        return false;
    };
    let is_last = !live.contains(entry) && reads.iter().filter(|read| **read == entry).count() == 1;
    if is_last {
        *operand = Operand::Move(std::mem::replace(place, Place::Local(LocalId(0))));
    }
    is_last
}

#[cfg(test)]
mod tests;
