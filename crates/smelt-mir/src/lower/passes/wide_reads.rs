//! Reads of a union place that a test narrowed, used where any arm will do.
//!
//! ```ts
//! function f(o: { v: number | string }, k: { v: number }): string {
//!   o.v = "li";
//!   k.v = 4;
//!   return String(o.v);
//! }
//! ```
//!
//! TypeScript types the last read `string`: the assignment narrowed it, and
//! nothing it sees changed `o.v` since. When `o` and `k` are one object, Node
//! prints `4`. Lowering reads the place at the narrowed type, and that read
//! throws a `TypeError` for a value of another arm, because no Rust `string` is
//! that value. `String(..)` never needed a `string`, though.
//!
//! So a temporary that holds such a read keeps the declared type when every use
//! of it accepts the declared type: conversion to text, printing, `===`, and a
//! slot (a parameter, a result, a variable, a property) declared at that type.
//! The value read is the same one, at the same point of the program; only the
//! check of its arm goes. A use that needs the narrow type keeps the check.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, PrimitiveCastOp, Type, TypeId, type_normalize::peel_optional};

use crate::{
    BasicBlock, BodyOwner, BuiltinFn, Callee, LocalDecl, LocalId, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

use super::super::LoweringFacts;

/// Per temporary that holds a narrowed read, the declared type of the place.
type DeclaredTypes = HashMap<LocalId, TypeId>;

/// A body's locals and its blocks.
type BodyParts<'mir> = (&'mir mut Vec<LocalDecl>, &'mir mut Vec<BasicBlock>);

/// Keeps the declared type of every narrowed read whose uses accept it.
pub(in crate::lower) fn keep_declared_types(mir: &mut Mir, facts: &LoweringFacts) {
    if facts.narrowed_reads.values().all(Vec::is_empty) {
        return;
    }
    let widened: Vec<(BodyOwner, DeclaredTypes)> = facts
        .narrowed_reads
        .iter()
        .filter_map(|(owner, reads)| {
            let kept = accepted_reads(mir, *owner, reads);
            (!kept.is_empty()).then_some((*owner, kept))
        })
        .collect();
    for (owner, reads) in widened {
        if let Some((locals, blocks)) = body_mut(mir, owner) {
            widen(locals, blocks, &reads);
        }
    }
}

/// The locals and blocks of the body `owner`.
fn body_mut(mir: &mut Mir, owner: BodyOwner) -> Option<BodyParts<'_>> {
    match owner {
        BodyOwner::Function(id) => mir
            .functions
            .iter_mut()
            .find(|function| function.id == id)
            .map(|function| (&mut function.locals, &mut function.blocks)),
        BodyOwner::Closure(id) => mir
            .closures
            .iter_mut()
            .find(|closure| closure.id == id)
            .map(|closure| (&mut closure.locals, &mut closure.blocks)),
    }
}

/// Those of `reads` (a temporary and the declared type of the place it reads)
/// each use of which accepts the declared type.
fn accepted_reads(mir: &Mir, owner: BodyOwner, reads: &[(LocalId, TypeId)]) -> DeclaredTypes {
    let (Some(body), Some(result)) = (mir.body(owner), result_type(mir, owner)) else {
        return HashMap::new();
    };
    let uses = Uses {
        mir,
        locals: body.locals,
        result,
        reads: reads.iter().copied().collect(),
    };
    let mut refused = HashSet::new();
    for block in body.blocks {
        for statement in &block.statements {
            uses.refuse_in_statement(statement, &mut refused);
        }
        if let Some(terminator) = &block.terminator {
            uses.refuse_in_terminator(terminator, &mut refused);
        }
    }
    uses.reads
        .into_iter()
        .filter(|(local, _)| !refused.contains(local))
        .collect()
}

/// Whether `operand` is a constant or a local, and reads no index.
const fn is_plain(operand: &Operand) -> bool {
    operand.local().is_some() || matches!(operand, Operand::Const(_))
}

/// The type the body `owner` answers.
fn result_type(mir: &Mir, owner: BodyOwner) -> Option<TypeId> {
    match owner {
        BodyOwner::Function(id) => mir.function(id).map(|function| function.return_ty),
        BodyOwner::Closure(id) => mir
            .closures
            .iter()
            .find(|closure| closure.id == id)
            .map(|closure| closure.return_ty),
    }
}

/// The narrowed reads of one body, and what their uses are judged by.
struct Uses<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body's locals.
    locals: &'mir [LocalDecl],
    /// The type the body answers.
    result: TypeId,
    /// By temporary, the declared type of the place it reads.
    reads: DeclaredTypes,
}

impl Uses<'_> {
    /// The narrowed read `operand` is, with its declared type.
    fn read(&self, operand: &Operand) -> Option<(LocalId, TypeId)> {
        let local = operand.local()?;
        self.reads.get(&local).map(|declared| (local, *declared))
    }

    /// Adds `operand` to `refused` unless a slot of type `slot` takes it at its
    /// declared type, and with it every read it uses to find its value.
    fn refuse_unless_slot(
        &self,
        operand: &Operand,
        slot: Option<TypeId>,
        refused: &mut HashSet<LocalId>,
    ) {
        if let Some((local, declared)) = self.read(operand)
            && slot != Some(declared)
        {
            refused.insert(local);
        }
        self.refuse_projection(operand, refused);
    }

    /// Adds to `refused` the reads `operand` goes through: the index `xs[t]`
    /// reads is a number, whatever takes the element.
    fn refuse_projection(&self, operand: &Operand, refused: &mut HashSet<LocalId>) {
        if operand.local().is_none() {
            self.refuse_all(|visit| operand.read_locals(visit), refused);
        }
    }

    /// Adds to `refused` the reads `statement` needs at their narrow type.
    fn refuse_in_statement(&self, statement: &Statement, refused: &mut HashSet<LocalId>) {
        match statement {
            Statement::Assign {
                dest,
                value: Rvalue::Use(operand),
            } => self.refuse_unless_slot(operand, self.local_type(*dest), refused),
            Statement::AssignPlace {
                place,
                value: Rvalue::Use(operand),
            } => {
                self.refuse_unless_slot(operand, self.place_type(place), refused);
                self.refuse_all(|visit| place.read_locals(visit), refused);
            }
            Statement::Assign { value, .. } => self.refuse_in_value(value, refused),
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => {
                self.refuse_all(|visit| statement.read_locals(visit), refused);
            }
        }
    }

    /// Adds to `refused` the reads `value` needs at their narrow type.
    fn refuse_in_value(&self, value: &Rvalue, refused: &mut HashSet<LocalId>) {
        if self.accepts_any_arm(value) {
            return;
        }
        self.refuse_all(|visit| value.read_locals(visit), refused);
    }

    /// Whether `value` is an operation on its operands themselves whose answer
    /// is the same from the declared type as from the narrowed one.
    fn accepts_any_arm(&self, value: &Rvalue) -> bool {
        if let Rvalue::PrimitiveCast {
            op: PrimitiveCastOp::ToString,
            operand,
        } = value
        {
            return self.converts_to_text(operand);
        }
        let Rvalue::Binary { op, lhs, rhs } = value else {
            return false;
        };
        if matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq) {
            return [lhs, rhs].into_iter().all(is_plain)
                && (self.read(lhs).is_none() || self.read(rhs).is_none());
        }
        *op == BinOp::Add
            && ((self.is_text(lhs) && self.converts_to_text(rhs))
                || (self.is_text(rhs) && self.converts_to_text(lhs)))
    }

    /// Whether `operand` is text whatever the narrowed reads are typed.
    fn is_text(&self, operand: &Operand) -> bool {
        match operand {
            Operand::Const(crate::Constant::String(_) | crate::Constant::StringUnits(_)) => true,
            Operand::Const(_) => false,
            Operand::Copy(_) | Operand::Move(_) => operand.local().is_some_and(|local| {
                !self.reads.contains_key(&local)
                    && self
                        .local_type(local)
                        .is_some_and(|ty| self.mir.types.get(ty) == Some(&Type::String))
            }),
        }
    }

    /// Whether `operand` is a narrowed read every arm of whose declared type has
    /// a text of its own, as an absence has. An object's text can run its `toString`, which lowering
    /// resolves from the narrowed type.
    fn converts_to_text(&self, operand: &Operand) -> bool {
        self.read(operand).is_some_and(|(_, declared)| {
            let (present, ..) = peel_optional(&self.mir.types, declared);
            matches!(
                self.mir.types.get(present),
                Some(Type::Union(arms)) if arms.iter().all(|arm| matches!(
                    self.mir.types.get(*arm),
                    Some(Type::String | Type::Float | Type::FixedInt(_) | Type::Bool | Type::BigInt)
                ))
            )
        })
    }

    /// Adds to `refused` the reads `terminator` needs at their narrow type.
    fn refuse_in_terminator(&self, terminator: &Terminator, refused: &mut HashSet<LocalId>) {
        match terminator {
            Terminator::Return(operand) => {
                self.refuse_unless_slot(operand, Some(self.result), refused);
            }
            Terminator::Call {
                callee: Callee::Builtin(BuiltinFn::ConsoleLog { .. }),
                args,
                ..
            } => {
                for argument in args {
                    self.refuse_projection(argument, refused);
                }
            }
            Terminator::Call {
                callee: Callee::Static(function, _),
                args,
                ..
            } => {
                let target = self.mir.function(*function);
                for (index, argument) in args.iter().enumerate() {
                    let slot = target
                        .filter(|own| own.type_params.is_empty() && own.rest.is_none())
                        .and_then(|own| own.locals.get(own.params.get(index)?.index()))
                        .map(|param| param.ty);
                    self.refuse_unless_slot(argument, slot, refused);
                }
            }
            Terminator::Goto(_)
            | Terminator::Call { .. }
            | Terminator::Await { .. }
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Throw(_) => {
                self.refuse_all(|visit| terminator.read_locals(visit), refused);
            }
        }
    }

    /// Adds every read `walk` visits to `refused`.
    fn refuse_all(
        &self,
        walk: impl FnOnce(&mut dyn FnMut(LocalId)),
        refused: &mut HashSet<LocalId>,
    ) {
        walk(&mut |local| {
            if self.reads.contains_key(&local) {
                refused.insert(local);
            }
        });
    }

    /// The declared type of `local`.
    fn local_type(&self, local: LocalId) -> Option<TypeId> {
        self.locals.get(local.index()).map(|decl| decl.ty)
    }

    /// The declared type of `place`: a local, or a property of a record that is
    /// not generic.
    fn place_type(&self, place: &Place) -> Option<TypeId> {
        match place {
            Place::Local(local) => self.local_type(*local),
            Place::Field { base, field } => {
                let Some(Type::Class { name, args }) = self.mir.types.get(self.local_type(*base)?)
                else {
                    return None;
                };
                let class = self.mir.classes.iter().find(|own| own.name == *name);
                let shape = self.mir.interfaces.iter().find(|own| own.name == *name);
                let fields = class
                    .map(|own| &own.fields)
                    .or_else(|| shape.map(|own| &own.fields))
                    .filter(|_| args.is_empty())?;
                fields
                    .iter()
                    .find(|own| own.name == *field)
                    .map(|own| own.ty)
            }
            Place::Index { .. } | Place::Global { .. } => None,
        }
    }
}

/// Gives each of `reads` its declared type, in its declaration and where it is
/// read.
fn widen(locals: &mut [LocalDecl], blocks: &mut [BasicBlock], reads: &DeclaredTypes) {
    for (local, declared) in reads {
        if let Some(decl) = locals.get_mut(local.index()) {
            decl.ty = *declared;
        }
    }
    for block in blocks {
        // Inside a `try` the narrowing is a call of its own, for its throw.
        let Some(Terminator::Call {
            callee: Callee::Op(op, _),
            dest,
            target,
            ..
        }) = &block.terminator
        else {
            continue;
        };
        if let Rvalue::UnknownCast { value, .. } = op.as_ref()
            && reads.contains_key(dest)
        {
            let read = Statement::Assign {
                dest: *dest,
                value: Rvalue::Use(value.clone()),
            };
            let next = Terminator::Goto(*target);
            block.statements.push(read);
            block.terminator = Some(next);
        }
    }
}
