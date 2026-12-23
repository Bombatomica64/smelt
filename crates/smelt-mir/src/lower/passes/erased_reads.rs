//! Member reads of an erased value, inside a `try`.
//!
//! `v.x` throws a `TypeError` when `v` is absent. A typed receiver is proven
//! present before the read, but an erased one is only known at run time, so its
//! read is a place that can throw. Outside a `try` the throw unwinds to the call
//! a `try` surrounds. A read written directly in a `try` has no call around it,
//! so this pass gives it the handler's unwind edge.
//!
//! The edge goes to the statement that holds the read, not to the read:
//! `t = a.size !== b.size` becomes one call with two reads in it. Every operand
//! of a statement is a pure read, so which of them throws first cannot be told
//! from outside, and no read gets a temporary of its own. Only a statement that
//! cannot be a call takes its reads one by one, each into a temporary before it:
//!
//! - a write to a place, and a branch, which are not calls;
//! - an operation that suspends the body, whose text awaits and so cannot run
//!   where a panic is caught.
//!
//! A call with an unwind edge needs nothing: its arguments are read under it.
//!
//! A write to a member of an erased value throws too, when the value is absent or
//! a primitive. JavaScript throws after it evaluated the assigned value, so the
//! check ([`Rvalue::PropertyWriteCheck`]) comes last before the write. A `delete`
//! of a member is an operation, and gets the edge as one.
//!
//! So does a write past the end of a typed list, which would leave a gap the
//! list has no value for ([`Rvalue::ListGapCheck`]).

use smelt_hir::{OriginalNameTable, Span, Symbol, SymbolInterner, Type, TypeInterner};

use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, ExceptionHandler, IndexBounds, LocalDecl,
    LocalId, Mir, NegativeIndex, Operand, Place, Read, ReadMut, Rvalue, Statement, Terminator,
};

use super::super::erased_receivers::ErasedReceivers;
use super::super::scope::HandlerMarks;
use super::super::{LowerError, LoweringFacts};
use super::checked_reads::{Check, call_destinations, guard_statement, insert_checks, push_temp};

/// Gives every read, inside a `try`, of a member of an erased value the
/// handler's unwind edge (see the module docs), and keeps `facts` true of the
/// blocks it splits.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn guard_erased_reads(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
) -> Result<(), LowerError> {
    let erased = ErasedReceivers::of_mir(mir);
    let Mir {
        functions,
        closures,
        types,
        names,
        symbols,
        ..
    } = mir;
    let bodies = functions
        .iter_mut()
        .map(|function| {
            (
                BodyOwner::Function(function.id),
                &mut function.locals,
                &mut function.blocks,
            )
        })
        .chain(closures.iter_mut().map(|closure| {
            (
                BodyOwner::Closure(closure.id),
                &mut closure.locals,
                &mut closure.blocks,
            )
        }));
    for (owner, locals, blocks) in bodies {
        let Some(marks) = facts
            .handler_marks
            .get_mut(&owner)
            .filter(|marks| !marks.is_empty())
        else {
            continue;
        };
        let mut body = GuardedBody {
            erased: &erased,
            names: Names { names, symbols },
            types,
            locals,
            blocks,
            marks,
        };
        body.guard().map_err(|message| LowerError {
            message: format!("{owner:?}: {message}"),
            span: None,
        })?;
    }
    Ok(())
}

/// How a statement with a throwing read gets the unwind edge.
enum Guard {
    /// The statement becomes the call.
    Whole,
    /// Each read becomes a call before it.
    PerRead,
}

/// The source names of a program's members.
#[derive(Clone, Copy)]
struct Names<'a> {
    /// The names as written.
    names: &'a OriginalNameTable,
    /// The names as rendered, for one that is written the same.
    symbols: &'a SymbolInterner,
}

impl Names<'_> {
    /// The key `field` stands for, as a constant.
    fn key(self, field: Symbol) -> Option<Operand> {
        let name = self.names.get(field).or_else(|| self.symbols.get(field))?;
        Some(Operand::Const(Constant::String(name.to_owned())))
    }
}

/// What a statement writes to that can refuse it.
enum Write {
    /// A member of an erased value, by its key.
    Member(Operand),
    /// An element of a typed list, by its index.
    Element(Operand),
}

/// One body whose reads are being guarded.
struct GuardedBody<'a> {
    /// The types held erased.
    erased: &'a ErasedReceivers,
    /// The source names of its members.
    names: Names<'a>,
    /// The program's types.
    types: &'a mut TypeInterner,
    /// The body's locals.
    locals: &'a mut Vec<LocalDecl>,
    /// The body's blocks.
    blocks: &'a mut Vec<BasicBlock>,
    /// The handler of each position.
    marks: &'a mut HandlerMarks,
}

impl GuardedBody<'_> {
    /// Guards every position of the body that needs it.
    fn guard(&mut self) -> Result<(), String> {
        let call_dests = call_destinations(self.locals, self.blocks);
        // The blocks a split adds hold only what was already looked at: a block
        // is gone through from its end.
        for index in 0..self.blocks.len() {
            let block =
                BlockId(u32::try_from(index).map_err(|error| format!("too many blocks: {error}"))?);
            let count = self
                .blocks
                .get(index)
                .map_or(0, |found| found.statements.len());
            for position in (0..=count).rev() {
                let Some(handler) = self.marks.at(block, position) else {
                    continue;
                };
                match self.needed_guard(block, position) {
                    None => {}
                    Some(Guard::Whole) => {
                        guard_statement(
                            self.locals,
                            self.blocks,
                            self.marks,
                            &call_dests,
                            (block, position),
                        )?;
                    }
                    Some(Guard::PerRead) => self.guard_reads(block, position, handler)?,
                }
            }
        }
        Ok(())
    }

    /// What `position` of `block` needs, if it holds a read that can throw.
    fn needed_guard(&self, block: BlockId, position: usize) -> Option<Guard> {
        let found = self.blocks.get(block.index())?;
        let mut throws = false;
        if let Some(statement) = found.statements.get(position) {
            statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    throws |= self.can_throw(operand);
                }
            });
            throws |= self.refusable(statement).is_some() || self.needs_object(statement);
            let whole = matches!(statement, Statement::Assign { value, .. } if !suspends(value));
            return throws.then_some(if whole { Guard::Whole } else { Guard::PerRead });
        }
        let terminator = found.terminator.as_ref()?;
        let guarded = matches!(
            terminator,
            Terminator::Call { callee, unwind: Some(_), .. }
                if !matches!(callee, Callee::Op(value, _) if suspends(value))
        );
        terminator.reads(|operand| throws |= self.can_throw(operand));
        (throws && !guarded).then_some(Guard::PerRead)
    }

    /// Whether reading `operand` reads a member of an erased value: it is such a
    /// read, or the index of a typed one is.
    fn can_throw(&self, operand: &Operand) -> bool {
        match operand.place() {
            Some(Place::Field { base, .. }) => self.is_erased(*base),
            Some(Place::Index { base, index, .. }) => {
                self.is_erased(*base) || self.can_throw(index)
            }
            Some(Place::Local(_) | Place::Global { .. }) | None => false,
        }
    }

    /// The write `statement` makes that can throw, and the local it writes to:
    /// a member of an erased value (an absent value and a primitive hold none),
    /// or an element of a typed list (one past the end would leave a gap).
    fn refusable(&self, statement: &Statement) -> Option<(LocalId, Write)> {
        let Statement::AssignPlace { place, .. } = statement else {
            return None;
        };
        match place {
            Place::Field { base, field } if self.is_erased(*base) => {
                Some((*base, Write::Member(self.names.key(*field)?)))
            }
            Place::Index { base, index, .. } if self.is_erased(*base) => {
                Some((*base, Write::Member(index.as_ref().clone())))
            }
            Place::Index {
                base,
                index,
                negative: NegativeIndex::OutOfRange,
                bounds: IndexBounds::Total,
            } if self.is_typed_list(*base) => Some((*base, Write::Element(index.as_ref().clone()))),
            Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                None
            }
        }
    }

    /// Whether `local` holds a list of a typed element, which has no value for
    /// a gap.
    fn is_typed_list(&self, local: LocalId) -> bool {
        self.locals
            .get(local.index())
            .and_then(|decl| self.types.get(decl.ty))
            .is_some_and(|ty| {
                matches!(ty, Type::List(item)
                    if !matches!(self.types.get(*item), Some(Type::Unknown)))
            })
    }

    /// Whether `statement` is an operation on an erased value that throws when
    /// the value is absent: a `delete` of a member, or an `Object.assign` to it.
    fn needs_object(&self, statement: &Statement) -> bool {
        matches!(
            statement,
            Statement::Assign {
                value: Rvalue::DictRemoveKey { dict: object, .. }
                    | Rvalue::DictAssign { target: object, .. },
                ..
            } if object.local().is_some_and(|local| self.is_erased(local))
        )
    }

    /// Whether `local` holds an erased value.
    fn is_erased(&self, local: LocalId) -> bool {
        self.locals
            .get(local.index())
            .is_some_and(|decl| self.erased.member_read_can_throw(self.types, decl.ty))
    }

    /// Takes each throwing read of `position` into a temporary of its own, read
    /// before it under `handler`.
    fn guard_reads(
        &mut self,
        block: BlockId,
        position: usize,
        handler: ExceptionHandler,
    ) -> Result<(), String> {
        let Some(found) = self.blocks.get(block.index()) else {
            return Ok(());
        };
        let span = found.span;
        let mut checks = Vec::new();
        let mut taken = Ok(());
        if let Some(mut statement) = found.statements.get(position).cloned() {
            statement.reads_mut(|read| {
                if let ReadMut::Operand(operand) = read
                    && taken.is_ok()
                {
                    taken = self.take_reads(operand, span, &mut checks);
                }
            });
            // The write itself comes last: its value is read before it throws.
            if taken.is_ok()
                && let Some((receiver, write)) = self.refusable(&statement)
            {
                taken = self.check_write(receiver, write, span, &mut checks);
            }
            if let Some(slot) = self
                .blocks
                .get_mut(block.index())
                .and_then(|holder| holder.statements.get_mut(position))
            {
                *slot = statement;
            }
        } else if let Some(mut terminator) = found.terminator.clone() {
            terminator.reads_mut(|operand| {
                if taken.is_ok() {
                    taken = self.take_reads(operand, span, &mut checks);
                }
            });
            if let Some(holder) = self.blocks.get_mut(block.index()) {
                holder.terminator = Some(terminator);
            }
        }
        taken?;
        let first_new = self.blocks.len();
        let tail = insert_checks(self.blocks, block, position, checks, Some(handler))?;
        self.marks.split(block, position, first_new, tail);
        Ok(())
    }

    /// Adds to `checks` the one of `write` on `receiver`.
    fn check_write(
        &mut self,
        receiver: LocalId,
        write: Write,
        span: Span,
        checks: &mut Vec<Check>,
    ) -> Result<(), String> {
        let receiver = Operand::Copy(Place::Local(receiver));
        let none = self.types.intern(Type::UNDEFINED);
        checks.push(Check {
            op: match write {
                Write::Member(key) => Rvalue::PropertyWriteCheck { receiver, key },
                Write::Element(index) => Rvalue::ListGapCheck {
                    list: receiver,
                    index,
                },
            },
            ty: None,
            dest: push_temp(self.locals, none, span)?,
        });
        Ok(())
    }

    /// Replaces the throwing read in `operand` by a temporary, and adds the read
    /// into it to `reads`.
    fn take_reads(
        &mut self,
        operand: &mut Operand,
        span: Span,
        reads: &mut Vec<Check>,
    ) -> Result<(), String> {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return Ok(());
        };
        let (Place::Field { base, .. } | Place::Index { base, .. }) = place else {
            return Ok(());
        };
        if !self.is_erased(*base) {
            return match place {
                Place::Index { index, .. } => self.take_reads(index, span, reads),
                Place::Local(_) | Place::Field { .. } | Place::Global { .. } => Ok(()),
            };
        }
        let ty = self.types.intern(Type::Unknown);
        let dest = push_temp(self.locals, ty, span)?;
        let read = std::mem::replace(operand, Operand::Copy(Place::Local(dest)));
        reads.push(Check {
            op: Rvalue::Use(read),
            ty: Some(ty),
            dest,
        });
        Ok(())
    }
}

/// Whether `value` suspends the body, so that its text cannot run in a closure.
const fn suspends(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::GeneratorYield { .. } | Rvalue::GeneratorDelegate { .. } | Rvalue::Await(_)
    )
}

#[cfg(test)]
mod tests;
