//! Changes of an object that may be frozen.
//!
//! `Object.freeze`, `Object.seal` and `Object.preventExtensions` make every later
//! change of the object's properties throw a `TypeError`, through any alias of it
//! and in any function. In a program that calls one of them this pass puts an
//! [`Rvalue::ObjectIntegrityGuard`] before each statement that writes, adds or
//! removes a property.
//!
//! The guard stands where the change is made: JavaScript evaluates the object, the
//! key and the value first, and throws only then. So the operands are the ones the
//! statement itself uses, whatever expression they came from.
//!
//! `Object.assign` onto a dictionary or an erased value names its keys at run time.
//! It has no guard here: its own loop asks for each property it writes. A
//! private field is no property.

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    OriginalNameTable, PropertyChange, Span, Symbol, SymbolInterner, Type, TypeId, TypeInterner,
};

use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, GlobalProjection, LocalDecl, LocalId, Mir,
    MirListSpliceItem, Operand, Place, Rvalue, Statement, Terminator,
};

use super::super::scope::HandlerMarks;
use super::super::{LowerError, LoweringFacts};
use super::checked_reads::{Check, insert_checks, push_temp};

/// Guards every change of a property, in a program that sets an integrity level (see
/// the module docs), and keeps `facts` true of the blocks it splits.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn guard_frozen_writes(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
) -> Result<(), LowerError> {
    if !sets_integrity_levels(mir) {
        return Ok(());
    }
    let global_types: Vec<TypeId> = mir.globals.iter().map(|global| global.ty).collect();
    let none_ty = mir.types.intern(Type::UNDEFINED);
    let none_stored = HashSet::new();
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
        let mut body = ChangingBody {
            types,
            names,
            symbols,
            global_types: &global_types,
            none_ty,
            locals,
            blocks,
            marks: facts.handler_marks.entry(owner).or_default(),
            stored_back: facts
                .reads
                .get(&owner)
                .map_or(&none_stored, |reads| &reads.stored_back),
        };
        body.guard().map_err(|message| LowerError {
            message: format!("{owner:?}: {message}"),
            span: None,
        })?;
    }
    Ok(())
}

/// Whether some object of the program is ever frozen, sealed or made non-extensible.
pub(super) fn sets_integrity_levels(mir: &Mir) -> bool {
    let bodies = mir
        .functions
        .iter()
        .map(|function| &function.blocks)
        .chain(mir.closures.iter().map(|closure| &closure.blocks));
    bodies
        .flatten()
        .flat_map(|block| &block.statements)
        .any(|statement| matches!(statement.value(), Some(Rvalue::ObjectIntegritySet { .. })))
}

/// A change of a property: the object, what changes, and the operands that say how.
struct Change {
    /// The object.
    object: Changed,
    /// What happens to it.
    kind: PropertyChange,
    /// Its operands.
    args: Vec<Operand>,
}

/// The object a statement changes.
enum Changed {
    /// The one an operand holds.
    Held(Operand),
    /// The one a module-level binding holds.
    Global(u32),
}

/// A field that a class body defines.
struct Definition {
    /// The instance that gets it.
    instance: LocalId,
    /// Its name.
    key: Operand,
}

/// One body whose changes are being guarded.
struct ChangingBody<'a> {
    /// The program's types.
    types: &'a TypeInterner,
    /// The names of its members as written.
    names: &'a OriginalNameTable,
    /// The names as rendered, for one that is written the same.
    symbols: &'a SymbolInterner,
    /// The type of each module-level binding.
    global_types: &'a [TypeId],
    /// The type of a check, which answers nothing.
    none_ty: TypeId,
    /// The body's locals.
    locals: &'a mut Vec<LocalDecl>,
    /// The body's blocks.
    blocks: &'a mut Vec<BasicBlock>,
    /// The handler of each position.
    marks: &'a mut HandlerMarks,
    /// The locals lowering stores back into the place it read them from.
    stored_back: &'a HashSet<LocalId>,
}

impl ChangingBody<'_> {
    /// Guards every position of the body that changes a property.
    fn guard(&mut self) -> Result<(), String> {
        let definitions = self.definitions();
        // A block is gone through from its end, so the blocks a split adds hold only
        // what was already looked at.
        for index in 0..self.blocks.len() {
            let block =
                BlockId(u32::try_from(index).map_err(|error| format!("too many blocks: {error}"))?);
            let count = self
                .blocks
                .get(index)
                .map_or(0, |found| found.statements.len());
            let definition = definitions
                .get(&block)
                .and_then(|defined| self.stored_at(block, defined));
            for position in (0..=count).rev().filter(|at| Some(*at) != definition) {
                if let Some((change, span)) = self.change_at(index, position) {
                    self.insert(block, position, change, span)?;
                }
            }
        }
        Ok(())
    }

    /// The fields that class bodies define here, each by the block that follows the check
    /// that the instance lets it.
    fn definitions(&self) -> HashMap<BlockId, Definition> {
        self.blocks
            .iter()
            .filter_map(|block| {
                let Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    target,
                    ..
                }) = &block.terminator
                else {
                    return None;
                };
                let Rvalue::ObjectIntegrityGuard {
                    object,
                    change: PropertyChange::Define | PropertyChange::Redefine,
                    args,
                } = &**value
                else {
                    return None;
                };
                let definition = Definition {
                    instance: object.local()?,
                    key: args.first()?.clone(),
                };
                Some((*target, definition))
            })
            .collect()
    }

    /// The position in `block` that stores the field `defined`, when that is the first
    /// place the block writes: its definition, checked already.
    fn stored_at(&self, block: BlockId, defined: &Definition) -> Option<usize> {
        let statements = &self.blocks.get(block.index())?.statements;
        let at = statements
            .iter()
            .position(|statement| matches!(statement, Statement::AssignPlace { .. }))?;
        let Statement::AssignPlace {
            place: Place::Field { base, field },
            ..
        } = statements.get(at)?
        else {
            return None;
        };
        (*base == defined.instance && self.key(*field).as_ref() == Some(&defined.key)).then_some(at)
    }

    /// The change made at `position` of the block `index`, one past the last statement
    /// being its terminator, of an object that can be frozen.
    fn change_at(&self, index: usize, position: usize) -> Option<(Change, Span)> {
        let block = self.blocks.get(index)?;
        let change = match block.statements.get(position) {
            Some(Statement::AssignPlace { place, value }) => self.place_change(place, value),
            Some(statement) => statement.value().and_then(operation_change),
            None => match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    ..
                }) => operation_change(value),
                _ => None,
            },
        }?;
        self.can_be_frozen(&change.object)
            .then_some((change, block.span))
    }

    /// The change a write of `value` to `place` makes.
    fn place_change(&self, place: &Place, value: &Rvalue) -> Option<Change> {
        // The value a nested write changed is stored back, and a class declares its
        // accessors: neither is a write of the program.
        let is_stored_back = matches!(value, Rvalue::Use(changed)
            if changed.local().is_some_and(|local| self.stored_back.contains(&local)));
        if is_stored_back
            || matches!(
                value,
                Rvalue::StoreBack(..) | Rvalue::AccessorFunction { .. }
            )
        {
            return None;
        }
        let held = |base: LocalId| Changed::Held(Operand::Copy(Place::Local(base)));
        let (object, key) = match place {
            Place::Local(_) => return None,
            Place::Field { base, field } => (held(*base), self.key(*field)?),
            Place::Index { base, index, .. } => (held(*base), read_again(index)),
            Place::Global { base, projection } => (
                Changed::Global(*base),
                match projection {
                    GlobalProjection::Field(field) => self.key(*field)?,
                    GlobalProjection::Index { index, .. } => read_again(index),
                },
            ),
        };
        Some(Change {
            object,
            kind: PropertyChange::Write,
            args: vec![key],
        })
    }

    /// The property `field` stands for, as a constant; `None` for a private field.
    fn key(&self, field: Symbol) -> Option<Operand> {
        let name = self.names.get(field).or_else(|| self.symbols.get(field))?;
        (!name.starts_with('#')).then(|| Operand::Const(Constant::String(name.to_owned())))
    }

    /// Whether `object` is of a type whose values have properties that a frozen one
    /// keeps. The entries of a `Map` or a `Set` are none.
    fn can_be_frozen(&self, object: &Changed) -> bool {
        let held = match object {
            Changed::Held(operand) => operand
                .local()
                .and_then(|local| self.locals.get(local.index()))
                .map(|decl| decl.ty),
            Changed::Global(global) => usize::try_from(*global)
                .ok()
                .and_then(|at| self.global_types.get(at).copied()),
        };
        let present = held.and_then(|ty| {
            self.types
                .get(smelt_hir::type_normalize::peel_optional(self.types, ty).0)
        });
        if let Some(Type::Class { name, .. }) = present {
            // No level protects the elements of a typed array.
            return !self
                .symbols
                .get(*name)
                .is_some_and(smelt_stdlib::is_typed_array_class_name);
        }
        matches!(
            present,
            Some(
                Type::List(_)
                    | Type::Dict(..)
                    | Type::Union(_)
                    | Type::TypeParam { .. }
                    | Type::Unknown
            )
        )
    }

    /// Puts the guard of `change` before `position` of `block`.
    fn insert(
        &mut self,
        block: BlockId,
        position: usize,
        change: Change,
        span: Span,
    ) -> Result<(), String> {
        let handler = self.marks.at(block, position);
        let mut at = position;
        let object = match change.object {
            Changed::Held(operand) => operand,
            Changed::Global(global) => {
                let ty = usize::try_from(global)
                    .ok()
                    .and_then(|index| self.global_types.get(index).copied())
                    .ok_or_else(|| format!("global {global} is out of range"))?;
                let dest = push_temp(self.locals, ty, span)?;
                if let Some(holder) = self.blocks.get_mut(block.index()) {
                    holder.statements.insert(
                        position,
                        Statement::Assign {
                            dest,
                            value: Rvalue::GlobalGet { global },
                        },
                    );
                    self.marks.inserted(block, position);
                    at = at.saturating_add(1);
                }
                Operand::Copy(Place::Local(dest))
            }
        };
        let check = Check {
            op: Rvalue::ObjectIntegrityGuard {
                object,
                change: change.kind,
                args: change.args,
            },
            ty: None,
            dest: push_temp(self.locals, self.none_ty, span)?,
        };
        let first_new = self.blocks.len();
        let tail = insert_checks(self.blocks, block, at, [check], handler)?;
        self.marks.split(block, at, first_new, tail);
        Ok(())
    }
}

/// `operand` as the guard reads it, before the statement does.
fn read_again(operand: &Operand) -> Operand {
    match operand {
        Operand::Move(place) => Operand::Copy(place.clone()),
        Operand::Copy(_) | Operand::Const(_) => operand.clone(),
    }
}

/// How many items `items` adds by themselves, and the lists it adds the items of.
fn added(items: &[MirListSpliceItem]) -> (usize, Vec<Operand>) {
    let (spread, single): (Vec<_>, Vec<_>) = items.iter().partition(|item| item.spread);
    (
        single.len(),
        spread.iter().map(|item| read_again(&item.value)).collect(),
    )
}

/// The change `operation` makes to the object it writes through.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "recognises the operations on the properties of an object; every other one changes none"
)]
fn operation_change(operation: &Rvalue) -> Option<Change> {
    let from = |bound: &Option<Operand>, missing: f64| {
        bound
            .as_ref()
            .map_or(Operand::Const(Constant::Float(missing)), read_again)
    };
    let (object, change, args) = match operation {
        Rvalue::DictSet { dict, key, .. } => (dict, PropertyChange::Write, vec![read_again(key)]),
        Rvalue::DictRemoveKey { dict, key } => {
            (dict, PropertyChange::Delete, vec![read_again(key)])
        }
        Rvalue::ListVacate { list, index } => {
            (list, PropertyChange::Delete, vec![read_again(index)])
        }
        Rvalue::ListPush { list, .. } => (list, PropertyChange::Push(1), Vec::new()),
        Rvalue::ListExtend { list, other } => {
            (list, PropertyChange::Push(0), vec![read_again(other)])
        }
        Rvalue::ListUnshift { list, items } => {
            let (count, lists) = added(items);
            (list, PropertyChange::Unshift(count), lists)
        }
        Rvalue::ListPop { list, .. } => (list, PropertyChange::Pop, Vec::new()),
        Rvalue::ListShift { list } => (list, PropertyChange::Shift, Vec::new()),
        Rvalue::ListSplice {
            list,
            start,
            delete_count,
            items,
            mutate: true,
        } => {
            let (count, lists) = added(items);
            let mut args = vec![read_again(start), from(delete_count, f64::INFINITY)];
            args.extend(lists);
            (list, PropertyChange::Splice(count), args)
        }
        Rvalue::ListSort { list, .. } | Rvalue::ListReverse { list } => {
            (list, PropertyChange::Reorder, Vec::new())
        }
        Rvalue::ListFill {
            list, start, end, ..
        } => (
            list,
            PropertyChange::Fill,
            vec![from(start, 0.0_f64), from(end, f64::INFINITY)],
        ),
        Rvalue::ListCopyWithin {
            list,
            target,
            start,
            end,
        } => (
            list,
            PropertyChange::CopyWithin,
            vec![
                read_again(target),
                read_again(start),
                from(end, f64::INFINITY),
            ],
        ),
        Rvalue::ListResize { list, length, .. } => {
            (list, PropertyChange::Resize, vec![read_again(length)])
        }
        // The items of a set and the entries of a `Map` are no properties.
        Rvalue::SetAdd { .. }
        | Rvalue::SetRemove { .. }
        | Rvalue::SetClear { .. }
        | Rvalue::SetUpdate { .. }
        | Rvalue::DictClear { .. }
        // These ask for each property they write, as they write it.
        | Rvalue::DictAssign { .. }
        | Rvalue::DefineProperties { .. }
        | Rvalue::ReflectDefine { .. }
        | Rvalue::ReflectSet { .. }
        // Python has no such level.
        | Rvalue::DictSetDefault { .. }
        | Rvalue::DictPop { .. }
        | Rvalue::DictPopItem { .. }
        | Rvalue::DictUpdate { .. }
        | Rvalue::ListInsert { .. }
        | Rvalue::ListClear { .. }
        | Rvalue::ListRemove { .. }
        | Rvalue::PythonSliceDelete { .. }
        | Rvalue::PythonSliceAssign { .. }
        | Rvalue::PyListSort { .. }
        | Rvalue::PyListPopAt { .. }
        | Rvalue::PyListDeleteAt { .. } => return None,
        // `changes::tests` checks that no operation that writes gets here.
        _ => return None,
    };
    Some(Change {
        object: Changed::Held(read_again(object)),
        kind: change,
        args,
    })
}

#[cfg(test)]
mod tests;
