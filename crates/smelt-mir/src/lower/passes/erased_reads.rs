//! Member reads that can throw, inside a `try`.
//!
//! `v.x` throws a `TypeError` when `v` is absent. A typed receiver is proven
//! present before the read, but an erased one is only known at run time, so its
//! read is a place that can throw. So is the read of a typed property that a
//! wider view of its object may have left with a value of another type
//! ([`crate::stray_properties`]). Outside a `try` the throw unwinds to the call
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
//! An erased read answers `unknown`, which a temporary can hold. For a typed one
//! a check ([`Rvalue::PropertyReadCheck`]) comes before the statement, which then
//! reads the property itself.
//!
//! A property that a getter may answer ([`crate::getters`]) throws what the getter
//! does. Its read cannot be checked first, as that would run the getter twice: a
//! temporary holds what it answered. An assignment to one runs its setter, or throws
//! for want of one, and is an operation itself ([`Rvalue::PropertySet`]).
//!
//! A call with an unwind edge needs nothing: its arguments are read under it.
//!
//! A write to a member of an erased value throws too, when the value is absent or
//! a primitive. JavaScript throws after it evaluated the assigned value, so the
//! check ([`Rvalue::PropertyWriteCheck`]) comes last before the write. A `delete`
//! of a member is an operation, and gets the edge as one.

use smelt_hir::{
    DictProjectionOp, OriginalNameTable, Span, Symbol, SymbolInterner, Type, TypeId, TypeInterner,
};

use crate::getters::Getters;
use crate::opt::captured_operands::{FieldTypes, place_ty, plain_fields};
use crate::stray_properties::{PropertyKey, StrayProperties};
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, ExceptionHandler, LocalDecl, LocalId, Mir,
    Operand, Place, Read, ReadMut, Rvalue, Statement, Terminator,
};

use super::super::erased_receivers::ErasedReceivers;
use super::super::scope::HandlerMarks;
use super::super::{LowerError, LoweringFacts};
use super::checked_reads::{Check, call_destinations, guard_statement, insert_checks, push_temp};

/// Gives every member read inside a `try` that can throw the handler's unwind
/// edge (see the module docs), and keeps `facts` true of the blocks it splits.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn guard_erased_reads(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
) -> Result<(), LowerError> {
    if facts.handler_marks.values().all(HandlerMarks::is_empty) {
        return Ok(());
    }
    let erased = ErasedReceivers::of_mir(mir);
    let strays = StrayProperties::of(mir);
    let getters = Getters::of_mir(mir);
    let fields = plain_fields(mir);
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
            strays: &strays,
            getters: &getters,
            fields: &fields,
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

/// The properties `operation` reads as an operation and not as a place, each
/// with the value it reads it of: one (`o?.v`), or every one of a dictionary
/// (`Object.values(d)`, `{ ...d }`).
fn operation_reads(operation: Option<&Rvalue>) -> Vec<(&Operand, PropertyKey<'_>)> {
    match operation {
        Some(Rvalue::OptionalField { receiver, field }) => {
            vec![(receiver, PropertyKey::Field(*field))]
        }
        Some(
            Rvalue::OptionalIndex {
                receiver, index, ..
            }
            | Rvalue::DictGet {
                dict: receiver,
                key: index,
                ..
            },
        ) => vec![(receiver, PropertyKey::of_index(index))],
        Some(
            Rvalue::DictProjection {
                op: DictProjectionOp::Values | DictProjectionOp::Entries,
                dict,
            }
            | Rvalue::DictCopy { dict }
            | Rvalue::DictUpdate { other: dict, .. },
        ) => vec![(dict, PropertyKey::Computed)],
        Some(Rvalue::DictAssign { sources, .. }) => sources
            .iter()
            .map(|source| (source, PropertyKey::Computed))
            .collect(),
        _ => Vec::new(),
    }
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

/// One body whose reads are being guarded.
struct GuardedBody<'a> {
    /// The types held erased.
    erased: &'a ErasedReceivers,
    /// The typed properties that may hold a value of another type.
    strays: &'a StrayProperties,
    /// The properties a getter may answer.
    getters: &'a Getters,
    /// The types of the properties of the records without type parameters.
    fields: &'a FieldTypes,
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
            throws |= self.refusable(statement).is_some()
                || self.needs_object(statement)
                || self.sets_property(statement)
                || self.reads_stray(statement);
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

    /// Whether reading `operand` can throw: it reads a member of an erased value,
    /// or a typed property that may hold another value, or its index does.
    fn can_throw(&self, operand: &Operand) -> bool {
        operand.place().is_some_and(|place| {
            self.is_stray(place)
                || self.is_computed(place)
                || match place {
                    Place::Field { base, .. } => self.is_erased(*base),
                    Place::Index { base, index, .. } => {
                        self.is_erased(*base) || self.can_throw(index)
                    }
                    Place::Local(_) | Place::Global { .. } => false,
                }
        })
    }

    /// Whether a getter may answer the read of the typed property `place`.
    fn is_computed(&self, place: &Place) -> bool {
        matches!(place, Place::Field { base, field }
        if self.locals.get(base.index()).is_some_and(|decl| {
            self.getters.read_may_run(self.types, decl.ty, Some(*field))
        }))
    }

    /// Whether `statement` assigns a typed property that an accessor may answer
    /// for.
    fn sets_property(&self, statement: &Statement) -> bool {
        matches!(statement, Statement::AssignPlace { place, value }
            if self.is_computed(place)
                && !suspends(value)
                && !matches!(value, Rvalue::StoreBack(_)))
    }

    /// Whether `place` is a typed property that may hold a value of another type.
    fn is_stray(&self, place: &Place) -> bool {
        match place {
            Place::Field { base, field } => self.may_be_stray(*base, PropertyKey::Field(*field)),
            Place::Index { base, index, .. } => {
                self.may_be_stray(*base, PropertyKey::of_index(index))
            }
            Place::Local(_) | Place::Global { .. } => false,
        }
    }

    /// Whether the property `key` of the typed value `local` holds may be one.
    fn may_be_stray(&self, local: LocalId, key: PropertyKey<'_>) -> bool {
        self.locals
            .get(local.index())
            .is_some_and(|decl| self.strays.read_can_throw(decl.ty, key))
    }

    /// Whether an operation of `statement` reads such a property.
    fn reads_stray(&self, statement: &Statement) -> bool {
        operation_reads(statement.value())
            .into_iter()
            .any(|(object, key)| {
                object
                    .local()
                    .is_some_and(|local| self.may_be_stray(local, key))
            })
    }

    /// The member of an erased value `statement` writes, as the local that holds
    /// the value and the member's key. The write throws when the value is absent
    /// or a primitive, which hold no member.
    fn refusable(&self, statement: &Statement) -> Option<(LocalId, Operand)> {
        let Statement::AssignPlace { place, .. } = statement else {
            return None;
        };
        match place {
            Place::Field { base, field } if self.is_erased(*base) => {
                Some((*base, self.names.key(*field)?))
            }
            Place::Index { base, index, .. } if self.is_erased(*base) => {
                Some((*base, index.as_ref().clone()))
            }
            Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                None
            }
        }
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
                && let Some((receiver, key)) = self.refusable(&statement)
            {
                taken = self.check_write(receiver, key, span, &mut checks);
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
        let assigned = self.take_assignment(block, position, span, &mut checks)?;
        let first_new = self.blocks.len();
        let tail = insert_checks(self.blocks, block, position, checks, Some(handler))?;
        self.marks.split(block, position, first_new, tail);
        if assigned {
            self.marks.removed(tail, 0);
        }
        Ok(())
    }

    /// Makes the assignment at `position` of `block`, when an accessor may answer
    /// for the property, the last of `checks`: it throws what its setter does, after
    /// its value is read. Answers whether it did.
    fn take_assignment(
        &mut self,
        block: BlockId,
        position: usize,
        span: Span,
        checks: &mut Vec<Check>,
    ) -> Result<bool, String> {
        let statement = self
            .blocks
            .get(block.index())
            .and_then(|holder| holder.statements.get(position));
        let Some(Statement::AssignPlace { place, value }) =
            statement.filter(|found| self.sets_property(found)).cloned()
        else {
            return Ok(false);
        };
        let stored = if let Rvalue::Use(operand) = value {
            operand
        } else {
            let Some(ty) = place_ty(self.types, self.fields, self.locals, &place) else {
                return Ok(false);
            };
            let dest = push_temp(self.locals, ty, span)?;
            checks.push(Check {
                op: value,
                ty: Some(ty),
                dest,
            });
            Operand::Copy(Place::Local(dest))
        };
        if let Some(holder) = self.blocks.get_mut(block.index()) {
            holder.statements.remove(position);
        }
        let none = self.types.intern(Type::UNDEFINED);
        checks.push(Check {
            op: Rvalue::PropertySet {
                property: Operand::Copy(place),
                value: stored,
            },
            ty: None,
            dest: push_temp(self.locals, none, span)?,
        });
        Ok(true)
    }

    /// Adds to `checks` the one of a write of member `key` of `receiver`.
    fn check_write(
        &mut self,
        receiver: LocalId,
        key: Operand,
        span: Span,
        checks: &mut Vec<Check>,
    ) -> Result<(), String> {
        let none = self.types.intern(Type::UNDEFINED);
        checks.push(Check {
            op: Rvalue::PropertyWriteCheck {
                receiver: Operand::Copy(Place::Local(receiver)),
                key,
            },
            ty: None,
            dest: push_temp(self.locals, none, span)?,
        });
        Ok(())
    }

    /// Replaces the throwing read in `operand` by a temporary, and adds the read
    /// into it to `reads`. A typed read stays, and `reads` gets its check.
    fn take_reads(
        &mut self,
        operand: &mut Operand,
        span: Span,
        reads: &mut Vec<Check>,
    ) -> Result<(), String> {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return Ok(());
        };
        if self.is_computed(place)
            && let Some(ty) = place_ty(self.types, self.fields, self.locals, place)
        {
            return self.take_read(operand, ty, span, reads);
        }
        if self.is_stray(place) || self.is_computed(place) {
            if let Place::Index { index, .. } = place {
                self.take_reads(index, span, reads)?;
            }
            let none = self.types.intern(Type::UNDEFINED);
            reads.push(Check {
                op: Rvalue::PropertyReadCheck {
                    read: Operand::Copy(place.clone()),
                },
                ty: None,
                dest: push_temp(self.locals, none, span)?,
            });
            return Ok(());
        }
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
        self.take_read(operand, ty, span, reads)
    }

    /// Replaces the read `operand` of type `ty` by a temporary, and adds the read
    /// into it to `reads`.
    fn take_read(
        &mut self,
        operand: &mut Operand,
        ty: TypeId,
        span: Span,
        reads: &mut Vec<Check>,
    ) -> Result<(), String> {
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
