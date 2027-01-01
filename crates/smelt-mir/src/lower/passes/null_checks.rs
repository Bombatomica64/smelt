//! Conversions of an erased value to a type without `null`, inside a `try`.
//!
//! ```ts
//! try {
//!   names.set("k", JSON.parse(text));
//! } catch (error) { .. }
//! ```
//!
//! An erased `null` is no `string`, so its conversion throws a `TypeError`
//! (`smelt_not_null` in the runtime). The source writes no conversion: it is
//! where an erased value fills a typed slot. Outside a `try` the throw unwinds to
//! the call a `try` surrounds. One written directly in a `try` has no call around
//! it, so this pass gives it the handler's unwind edge.
//!
//! An operation takes the edge itself. A write to a property and a `return` are
//! no operations, and convert into a temporary before them
//! ([`Rvalue::UnknownCast`]). A call has the edge already, and its arguments are
//! converted under it.
//!
//! So does a `get` of a typed `Map`, whose entry may have been stored at another type
//! ([`super::map_entries`]).
//!
//! Which positions convert is the question [`super::wide_reads`] answers of a
//! narrowed read: whether the use takes any value. Python's `None` converts to a
//! value of the type, so its bodies have no such position.

use smelt_hir::{Language, TypeId};

use crate::{
    BasicBlock, BlockId, BodyOwner, LocalDecl, Mir, Operand, Place, Rvalue, Statement, Terminator,
};

use super::super::scope::HandlerMarks;
use super::super::{LowerError, LoweringFacts};
use super::checked_reads::{Check, call_destinations, guard_statement, insert_checks, push_temp};
use super::map_entries;
use super::wide_reads::{Conversion, ConversionAt, Records, body_mut, conversions};

/// Gives every conversion inside a `try` that refuses `null` the handler's unwind
/// edge (see the module docs), and keeps `facts` true of the blocks it splits.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn guard_conversions(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
) -> Result<(), LowerError> {
    if facts.handler_marks.values().all(HandlerMarks::is_empty) {
        return Ok(());
    }
    let mut found = Vec::new();
    let records = Records::of(mir);
    let mixes_maps = map_entries::may_be_foreign(mir);
    for (owner, marks) in &facts.handler_marks {
        if marks.is_empty() || is_python(mir, *owner) {
            continue;
        }
        let mut own = conversions(mir, &records, *owner);
        if mixes_maps {
            own.extend(map_entries::reads(mir, *owner));
            own.sort_by_key(|(block, position, _)| (block.0, *position));
            own.dedup_by_key(|(block, position, _)| (*block, *position));
        }
        own.retain(|(block, position, _)| marks.at(*block, *position).is_some());
        if !own.is_empty() {
            found.push((*owner, own));
        }
    }
    for (owner, own) in found {
        let (Some((locals, blocks)), Some(marks)) =
            (body_mut(mir, owner), facts.handler_marks.get_mut(&owner))
        else {
            continue;
        };
        guard_body(locals, blocks, marks, &own).map_err(|message| LowerError {
            message: format!("{owner:?}: {message}"),
            span: None,
        })?;
    }
    Ok(())
}

/// Whether the body `owner` is written in Python.
fn is_python(mir: &Mir, owner: BodyOwner) -> bool {
    let language = match owner {
        BodyOwner::Function(id) => mir.function(id).map(|function| function.language),
        BodyOwner::Closure(id) => mir.closure(id).map(|closure| closure.language),
    };
    language == Some(Language::Python)
}

/// Guards the positions `found` of one body, which are in order.
fn guard_body(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut Vec<BasicBlock>,
    marks: &mut HandlerMarks,
    found: &[ConversionAt],
) -> Result<(), String> {
    let call_dests = call_destinations(locals, blocks);
    // A split leaves the positions before it where they are.
    for (block, position, conversion) in found.iter().rev() {
        match conversion {
            Conversion::Operation => {
                guard_statement(locals, blocks, marks, &call_dests, (*block, *position))?;
            }
            Conversion::Stored(target) => {
                convert_first(locals, blocks, marks, (*block, *position), *target)?;
            }
        }
    }
    Ok(())
}

/// Converts the value the position stores or returns to `target`, before it and
/// under its handler.
fn convert_first(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut Vec<BasicBlock>,
    marks: &mut HandlerMarks,
    (block, position): (BlockId, usize),
    target: TypeId,
) -> Result<(), String> {
    let unwind = marks.at(block, position);
    let first_new = blocks.len();
    let Some(holder) = blocks.get_mut(block.index()) else {
        return Ok(());
    };
    let span = holder.span;
    let stored = match holder.statements.get_mut(position) {
        Some(Statement::AssignPlace {
            value: Rvalue::Use(value),
            ..
        }) => value,
        Some(_) => return Ok(()),
        None => match &mut holder.terminator {
            Some(Terminator::Return(value)) => value,
            _ => return Ok(()),
        },
    };
    let dest = push_temp(locals, target, span)?;
    let value = std::mem::replace(stored, Operand::Copy(Place::Local(dest)));
    let check = Check {
        op: Rvalue::UnknownCast { value, target },
        ty: Some(target),
        dest,
    };
    let tail = insert_checks(blocks, block, position, [check], unwind)?;
    marks.split(block, position, first_new, tail);
    Ok(())
}
