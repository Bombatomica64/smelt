//! The `Function.prototype.name` a function-typed storage slot provably holds.
//!
//! A function's name is fixed when the function value is created
//! ([`super::function_name`]). A read whose operand is a local follows that
//! local back to its closure definition; a read whose operand is a *slot* —
//! a class field (`k.handler`, `K.handler` on a per-evaluation statics frame)
//! or a module global (a static field `K.handler`, a module `let`) — is
//! answered here, from every write to that slot in the whole program.
//!
//! # The rule
//!
//! A slot's name is known when every value the program stores into it is a
//! closure definition, and all of those closures report the same name. The
//! stores are:
//!
//! * a global's initializer (`MirGlobalInit::Call`: the value its nullary
//!   initializer function returns) and every `GlobalSet` of it;
//! * a field's `AssignPlace` (`this.f = ..` in a constructor, `k.f = ..`
//!   anywhere), the field initializers of a `Struct` literal, and a
//!   `Place::Global` field projection.
//!
//! A stored value counts as a closure definition when it is an
//! `Rvalue::Closure`, or a local the storing body assigns exactly once (an
//! `undefined` placeholder aside) followed through plain copies to one. Any
//! other stored value — a parameter, a call result, a value read from another
//! slot, a constant — makes the slot's name unknown, and the read keeps the
//! anonymous `""` it answered before.
//!
//! Field slots are keyed by the field's symbol alone, not by its class, so a
//! subclass writing an inherited field, or two classes sharing a field name,
//! are judged together: a disagreement only loses the static answer, never
//! picks the wrong name.
//!
//! # Requirements
//!
//! Behavior: a slot answered here holds, at every read, a function created
//! by one of the counted closure definitions, so its JavaScript `name` is
//! that definition's. That holds because every typed store into the slot is
//! one of the statements above; an erased value never reaches a typed slot
//! without a typed store (an erased object view of an instance is a snapshot
//! or a live view whose writes land through the class's own setters, which
//! are MIR bodies scanned here).
//! Type preservation: the answer is a string constant; no value changes type.

use std::collections::{HashMap, HashSet};

use smelt_hir::Symbol;
use smelt_mir::opt::shared_locals::SharedLocals;
use smelt_mir::{
    BasicBlock, ClosureId, Constant, GlobalProjection, LocalId, Mir, MirBody, MirClosure,
    MirGlobalInit, Operand, Place, Rvalue, Statement, Terminator,
};

/// How many `a = b` copies are followed back to a closure definition.
const COPY_CHAIN_LIMIT: usize = 16;

/// A storage slot a function value can be read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum FunctionSlot {
    /// A module global, by index into `Mir::globals`.
    Global(u32),
    /// A class field, by field symbol (every class's field of that name).
    Field(Symbol),
}

/// What the program stores into one slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotContents {
    /// Only closures whose shared name is this (`None`: anonymous); the first
    /// one seen is kept to answer its definition.
    Closures(Option<Symbol>, ClosureId),
    /// Something that is not a closure definition, or closures of different
    /// names.
    Unknown,
}

/// A body, with the locals of it that some closure can change.
pub(super) struct OwnBody<'b> {
    /// Its blocks.
    blocks: &'b [BasicBlock],
    /// The locals a statement elsewhere can write.
    shared: Option<&'b HashSet<LocalId>>,
}

impl<'b> OwnBody<'b> {
    /// The body `body`, of the program `shared` was computed for.
    pub(super) fn of(body: MirBody<'b>, shared: &'b SharedLocals) -> Self {
        Self {
            blocks: body.blocks,
            shared: shared.of_body(body.owner),
        }
    }
}

/// Every function-typed slot's stores, computed once per program.
#[derive(Debug, Default)]
pub(crate) struct SlotFunctions {
    /// Contents per slot; a slot never stored to is absent.
    slots: HashMap<FunctionSlot, SlotContents>,
    /// Every closure stored into each slot, whatever its name; `None` for a slot
    /// something else is stored into.
    stored: HashMap<FunctionSlot, Option<Vec<ClosureId>>>,
}

impl SlotFunctions {
    /// Scan every function and closure body of `mir`.
    pub(crate) fn of(mir: &Mir) -> Self {
        let mut slots = Self::default();
        let shared = SharedLocals::of(mir);
        for (position, global) in mir.globals.iter().enumerate() {
            let Ok(index) = u32::try_from(position) else {
                continue;
            };
            let contents = match &global.init {
                MirGlobalInit::Call(func) => mir
                    .function(*func)
                    .map_or(SlotContents::Unknown, |function| {
                        returned_closure(mir, &OwnBody::of(function.as_mir_body(), &shared))
                    }),
                MirGlobalInit::Constant(_) => SlotContents::Unknown,
            };
            slots.record(FunctionSlot::Global(index), contents);
        }
        for body in mir.bodies() {
            slots.scan_body(mir, &OwnBody::of(body, &shared));
        }
        slots
    }

    /// The closure every store into `slot` creates, when they agree on one
    /// name: the first such closure (its name is the slot's name).
    pub(super) fn closure(&self, slot: FunctionSlot) -> Option<ClosureId> {
        match self.slots.get(&slot)? {
            SlotContents::Closures(_, closure) => Some(*closure),
            SlotContents::Unknown => None,
        }
    }

    /// Every closure the program stores into `slot`, when it stores nothing
    /// else there.
    pub(super) fn every_closure(&self, slot: FunctionSlot) -> Option<&[ClosureId]> {
        self.stored.get(&slot)?.as_deref()
    }

    /// Whether `operand`, read in `body`, can only hold closures that
    /// `accepts` takes: the one it is assigned, or those stored into the global
    /// it reads. A field is not answered here, because which class declares it
    /// takes the types of the body.
    pub(super) fn only_holds(
        &self,
        mir: &Mir,
        body: &OwnBody<'_>,
        operand: &Operand,
        accepts: impl Fn(&MirClosure) -> bool,
    ) -> bool {
        let held = match operand_source(body, operand) {
            Some(Rvalue::Closure { id, .. }) => std::slice::from_ref(id),
            Some(Rvalue::GlobalGet { global }) => {
                match self.every_closure(FunctionSlot::Global(*global)) {
                    Some(stored) => stored,
                    None => return false,
                }
            }
            _ => return false,
        };
        held.iter().all(|id| {
            usize::try_from(id.0)
                .ok()
                .and_then(|index| mir.closures.get(index))
                .is_some_and(&accepts)
        })
    }

    /// Merge one store's `contents` into `slot`.
    fn record(&mut self, slot: FunctionSlot, contents: SlotContents) {
        let stored = self.stored.entry(slot).or_insert_with(|| Some(Vec::new()));
        match contents {
            SlotContents::Closures(_, closure) => {
                if let Some(all) = stored {
                    all.push(closure);
                }
            }
            SlotContents::Unknown => *stored = None,
        }
        let merged = match (self.slots.get(&slot), contents) {
            (None, first_store) => first_store,
            (Some(SlotContents::Closures(seen, first)), SlotContents::Closures(name, _))
                if *seen == name =>
            {
                SlotContents::Closures(name, *first)
            }
            _ => SlotContents::Unknown,
        };
        self.slots.insert(slot, merged);
    }

    /// Record every slot store in one body.
    fn scan_body(&mut self, mir: &Mir, body: &OwnBody<'_>) {
        let stores = body.blocks.iter().flat_map(|block| &block.statements);
        for statement in stores {
            let (slot, value) = match statement {
                Statement::AssignPlace {
                    place: Place::Field { field, .. },
                    value,
                } => (FunctionSlot::Field(*field), value),
                Statement::AssignPlace {
                    place:
                        Place::Global {
                            projection: GlobalProjection::Field(field),
                            ..
                        },
                    value,
                } => (FunctionSlot::Field(*field), value),
                Statement::Assign { value, .. }
                | Statement::AssignPlace { value, .. }
                | Statement::DictEntryUpdate { value, .. } => {
                    self.scan_nested_stores(mir, body, value);
                    continue;
                }
                Statement::StorageLive(_) => continue,
            };
            let contents = stored_closure(mir, body, value);
            self.record(slot, contents);
            self.scan_nested_stores(mir, body, value);
        }
    }

    /// Record the stores an rvalue makes besides its destination: a
    /// `GlobalSet` and a `Struct` literal's field initializers.
    fn scan_nested_stores(&mut self, mir: &Mir, body: &OwnBody<'_>, rvalue: &Rvalue) {
        if let Rvalue::GlobalSet { global, value } = rvalue {
            let contents = operand_closure(mir, body, value);
            self.record(FunctionSlot::Global(*global), contents);
        }
        if let Rvalue::Struct { fields, .. } = rvalue {
            for (field, initializer) in fields {
                let contents = operand_closure(mir, body, initializer);
                self.record(FunctionSlot::Field(*field), contents);
            }
        }
    }
}

/// The closure a nullary initializer returns, when every `return` returns one
/// closure name.
fn returned_closure(mir: &Mir, body: &OwnBody<'_>) -> SlotContents {
    let mut contents = None;
    for block in body.blocks {
        if let Some(Terminator::Return(operand)) = &block.terminator {
            let returned = operand_closure(mir, body, operand);
            contents = Some(match (contents, returned) {
                (None, first_return) => first_return,
                (Some(SlotContents::Closures(seen, first)), SlotContents::Closures(name, _))
                    if seen == name =>
                {
                    SlotContents::Closures(name, first)
                }
                _ => SlotContents::Unknown,
            });
        }
    }
    contents.unwrap_or(SlotContents::Unknown)
}

/// The closure a stored rvalue creates.
fn stored_closure(mir: &Mir, body: &OwnBody<'_>, value: &Rvalue) -> SlotContents {
    if let Rvalue::Closure { id, .. } = value {
        return closure_contents(mir, *id);
    }
    if let Rvalue::Use(operand) = value {
        return operand_closure(mir, body, operand);
    }
    SlotContents::Unknown
}

/// The closure an operand of a body holds, followed through the body's
/// single-assignment locals.
fn operand_closure(mir: &Mir, body: &OwnBody<'_>, operand: &Operand) -> SlotContents {
    match operand_source(body, operand) {
        Some(Rvalue::Closure { id, .. }) => closure_contents(mir, *id),
        _ => SlotContents::Unknown,
    }
}

/// What an operand of a body was first computed by, followed through copies
/// between the body's single-assignment locals.
fn operand_source<'b>(body: &OwnBody<'b>, operand: &Operand) -> Option<&'b Rvalue> {
    let (Operand::Copy(Place::Local(mut local)) | Operand::Move(Place::Local(mut local))) =
        operand.clone()
    else {
        return None;
    };
    for _ in 0..COPY_CHAIN_LIMIT {
        // A closure that writes it can have run since.
        if body.shared.is_some_and(|shared| shared.contains(&local)) {
            return None;
        }
        let value = single_assigned_value(body.blocks, local)?;
        let Rvalue::Use(Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source))) =
            value
        else {
            return Some(value);
        };
        local = *source;
    }
    None
}

/// A closure definition's contents: its name and itself.
fn closure_contents(mir: &Mir, id: ClosureId) -> SlotContents {
    usize::try_from(id.0)
        .ok()
        .and_then(|index| mir.closures.get(index))
        .map_or(SlotContents::Unknown, |closure| {
            SlotContents::Closures(closure.name, id)
        })
}

/// The value of the one statement writing `local` in a body, ignoring an
/// `undefined` placeholder (`let f: F;`), or `None` when it is written by
/// anything else (a second write, a dict-entry binding, a caller or capture).
fn single_assigned_value(blocks: &[BasicBlock], local: LocalId) -> Option<&Rvalue> {
    let written_by_terminator = blocks.iter().any(|block| {
        let Some(Terminator::Call { dest, unwind, .. } | Terminator::Await { dest, unwind, .. }) =
            &block.terminator
        else {
            return false;
        };
        *dest == local
            || unwind
                .as_ref()
                .is_some_and(|handler| handler.exception_local == Some(local))
    });
    if written_by_terminator {
        return None;
    }
    let mut found = None;
    for statement in blocks.iter().flat_map(|block| &block.statements) {
        if let Statement::DictEntryUpdate { current, .. } = statement
            && *current == local
        {
            return None;
        }
        let value = if let Statement::Assign { dest, value } = statement
            && *dest == local
        {
            value
        } else if let Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        } = statement
            && *dest == local
        {
            value
        } else {
            continue;
        };
        if matches!(value, Rvalue::Use(Operand::Const(Constant::Undefined))) {
            continue;
        }
        if found.replace(value).is_some() {
            return None;
        }
    }
    found
}
