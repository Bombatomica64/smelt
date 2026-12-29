//! The parts that the answer moves out of their variables, as moves of the program.
//!
//! ```ts
//! for (const [name, parts] of entries) { out.push(join(name, parts)); }
//! ```
//!
//! A hand port takes `name` and `parts` out of the pair, since nothing reads the
//! pair again. A read of a field or of an item that hands its value to an owner is a
//! site, and the answer copies there only where the part is needed later. The
//! others become moves, although the rest of the variable may still be read. In
//! `TupleIndex` a move of the tuple says it of that item alone.
//!
//! As for a variable, whether Rust can take the value out is the emitter's to know:
//! what is behind a guard or a reference stays there, and the move is a copy.

use super::table::{Position, References};
use crate::{BodyOwner, LocalId, Mir, Operand, Place, ReadMut};

impl References {
    /// Whether some part leaves its variable.
    #[must_use]
    pub const fn moves_parts(&self) -> bool {
        !self.moved.is_empty()
    }

    /// Makes each read of a part that leaves its variable a move, in the program that
    /// these are the references of.
    pub fn give_up_parts(&self, mir: &mut Mir) {
        for (owner, position) in &self.moved {
            give_up(mir, *owner, *position);
        }
    }
}

/// Makes the read at `position` of the body of `owner` a move.
fn give_up(mir: &mut Mir, owner: BodyOwner, position: Position) {
    let blocks = match owner {
        BodyOwner::Function(id) => mir.functions.get_mut(id.index()).map(|it| &mut it.blocks),
        BodyOwner::Closure(id) => mir.closures.get_mut(id.index()).map(|it| &mut it.blocks),
    };
    let Some(block) = blocks.and_then(|all| all.get_mut(position.block.index())) else {
        return;
    };
    let mut left = position.operand;
    let mut visit = |operand: &mut Operand| {
        left = left.wrapping_sub(1);
        if left == 0
            && let Operand::Copy(place) = operand
        {
            *operand = Operand::Move(std::mem::replace(place, Place::Local(LocalId(0))));
        }
    };
    if let Some(index) = position.statement {
        if let Some(statement) = block.statements.get_mut(index) {
            statement.reads_mut(|read| {
                if let ReadMut::Operand(operand) = read {
                    visit(operand);
                }
            });
        }
    } else if let Some(terminator) = &mut block.terminator {
        terminator.reads_mut(visit);
    }
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
