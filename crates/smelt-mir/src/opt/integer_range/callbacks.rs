//! The callbacks whose index only a list operation gives.
//!
//! `xs.map((x, i) => ..)` calls its callback with the positions of the list, and
//! nobody else can call it: the closure is constructed into a local that this one
//! operation reads, or that is only moved into such a local. So the index is a whole number from 0 on when the callback
//! starts, below the largest length a list can have. No more than that is known:
//! the callback may shorten the list, or read another one, so a read at the index
//! keeps its bounds check.
//!
//! A closure that is stored, called, handed on or captured has another read, and
//! its parameters may be anything (`proofs/src/Turns.antt`).

use std::collections::HashMap;

use smelt_hir::{IntWidth, Language, Type, TypeId, TypeInterner};

use super::arithmetic::Range;
use super::{MAX_LENGTH, Value};
use crate::{
    BasicBlock, BodyOwner, Callee, ClosureId, LocalId, Mir, MirBody, MirClosure, MirClosureCapture,
    MirFunction, Rvalue, Statement, Terminator,
};

/// A closure that one list operation calls, and nothing else.
pub(super) struct Callback {
    /// The body that constructs it.
    owner: BodyOwner,
    /// The locals of that body that hold it, one after the other.
    holders: Vec<LocalId>,
    /// The position of its index parameter.
    position: usize,
    /// The local of its index parameter.
    pub(super) index: LocalId,
}

/// The callbacks of a program.
pub(super) type Callbacks = HashMap<ClosureId, Callback>;

/// The value of an index when its callback starts.
pub(super) fn index_value() -> Value {
    Value::whole(Range {
        lo: 0,
        hi: MAX_LENGTH - 1,
    })
}

/// The local that holds the callback of a list operation, and the position at
/// which it is given the index.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations that hand out an index are listed"
)]
fn called(value: &Rvalue) -> Option<(LocalId, usize)> {
    let (callback, position) = match value {
        Rvalue::ListCallback { callback, .. } | Rvalue::ListFromLengthMap { callback, .. } => {
            (callback, 1)
        }
        // After the accumulator, which may be anything.
        Rvalue::ListReduce { callback, .. } => (callback, 2),
        _ => return None,
    };
    Some((callback.local()?, position))
}

/// How often a body reads each local, and how often it writes it.
fn mentions(body: MirBody<'_>) -> HashMap<LocalId, (usize, usize)> {
    let mut counts: HashMap<LocalId, (usize, usize)> = HashMap::new();
    for block in body.blocks {
        let mut read = |local: LocalId| counts.entry(local).or_default().0 += 1;
        for statement in &block.statements {
            statement.read_locals(&mut read);
        }
        if let Some(terminator) = &block.terminator {
            terminator.read_locals(&mut read);
            if let Terminator::Call {
                callee: Callee::Op(op, _),
                ..
            } = terminator
            {
                op.read_locals(&mut read);
            }
        }
        let defined = block.statements.iter().filter_map(Statement::defs);
        for local in defined.chain(block.terminator.iter().filter_map(Terminator::defs)) {
            counts.entry(local).or_default().1 += 1;
        }
    }
    counts
}

/// The callbacks whose index is a `number`.
pub(super) fn callbacks(mir: &Mir, float: TypeId) -> Callbacks {
    let mut found = Callbacks::new();
    for body in mir.bodies() {
        let calls: Vec<(LocalId, usize)> = body
            .blocks
            .iter()
            .flat_map(BasicBlock::values)
            .filter_map(called)
            .collect();
        if calls.is_empty() {
            continue;
        }
        let holders = Holders::of(mir, body, float);
        for (local, position) in calls {
            if let Some((id, held)) = holders.closure(local, position)
                && let Some(closure) = mir.closure(id)
                && let Some(index) = number_parameter(closure, position, float)
            {
                found.insert(
                    id,
                    Callback {
                        owner: body.owner,
                        holders: held,
                        position,
                        index,
                    },
                );
            }
        }
    }
    found
}

/// What tells which closure a local of one body holds, and whether nobody else
/// has it.
struct Holders<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// The type `number`.
    float: TypeId,
    /// How often each local is read, and how often written.
    mentions: HashMap<LocalId, (usize, usize)>,
    /// What each local is assigned.
    values: HashMap<LocalId, &'mir Rvalue>,
}

impl<'mir> Holders<'mir> {
    /// Reads `body`.
    fn of(mir: &'mir Mir, body: MirBody<'mir>, float: TypeId) -> Self {
        let values = body
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| match statement {
                Statement::Assign { dest, value } => Some((*dest, value)),
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            })
            .collect();
        Self {
            mir,
            body,
            float,
            mentions: mentions(body),
            values,
        }
    }

    /// The closure that `local`, read by the operation that calls it, holds, and
    /// the locals it went through, if none of them has another use.
    fn closure(&self, local: LocalId, position: usize) -> Option<(ClosureId, Vec<LocalId>)> {
        let mut held = Vec::new();
        let mut current = local;
        // Each local is read once, by the one before it, so none comes twice.
        while self.is_handed_on_once(current) && self.takes_number(current, position) {
            held.push(current);
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "any other value may be a function that others have"
            )]
            match self.values.get(&current)? {
                Rvalue::Closure { id, .. } => return Some((*id, held)),
                Rvalue::Use(operand) => current = operand.local()?,
                _ => return None,
            }
        }
        None
    }

    /// Whether `local` is written once and read once, both in this body.
    fn is_handed_on_once(&self, local: LocalId) -> bool {
        let is_captured = |capture: &MirClosureCapture| capture.target_local == Some(local);
        self.mentions.get(&local) == Some(&(1, 1))
            && !self.body.params.contains(&local)
            && !self.body.captures.iter().any(is_captured)
    }

    /// Whether the functions `local` holds take a `number` at `position`.
    fn takes_number(&self, local: LocalId, position: usize) -> bool {
        let ty = self.body.local_decl(local).map(|decl| decl.ty);
        matches!(ty.and_then(|held| self.mir.types.get(held)), Some(Type::Function(function))
            if function.rest.is_none() && function.params.get(position) == Some(&self.float))
    }
}

/// The parameter of a TypeScript closure at `position`, if it is one `number`.
fn number_parameter(closure: &MirClosure, position: usize, float: TypeId) -> Option<LocalId> {
    let local = *closure.params.get(position)?;
    let ty = closure.locals.get(local.index())?.ty;
    (closure.language == Language::TypeScript && closure.rest.is_none() && ty == float)
        .then_some(local)
}

/// Says in the type of each callback that its index is the integer it became.
pub(super) fn retype_holders(
    callbacks: &Callbacks,
    widths: &[(ClosureId, IntWidth)],
    functions: &mut [MirFunction],
    closures: &mut [MirClosure],
    types: &mut TypeInterner,
) {
    for (closure, width) in widths {
        let Some(callback) = callbacks.get(closure) else {
            continue;
        };
        let locals = match callback.owner {
            BodyOwner::Function(id) => functions.get_mut(id.index()).map(|owner| &mut owner.locals),
            BodyOwner::Closure(id) => closures.get_mut(id.index()).map(|owner| &mut owner.locals),
        };
        let index_ty = types.intern(Type::FixedInt(*width));
        let Some(locals) = locals else {
            continue;
        };
        for local in &callback.holders {
            let Some(holder) = locals.get_mut(local.index()) else {
                continue;
            };
            let Some(Type::Function(function)) = types.get(holder.ty) else {
                continue;
            };
            let mut function = function.clone();
            if let Some(param) = function.params.get_mut(callback.position) {
                *param = index_ty;
                holder.ty = types.intern(Type::Function(function));
            }
        }
    }
}
