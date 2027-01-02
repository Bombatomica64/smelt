//! Calls of a function in a static field that need no receiver.
//!
//! ```text
//! class Tools { static speak: Say = (text) => text; }
//! Tools.speak("a");                    // `this` is `Tools`, and nothing asks
//! ```
//!
//! The receiver is the class as a value: an object without a type, made for the
//! call. Whoever has it can store any function into the static fields
//! ([`crate::untyped_fields`]), so a call that hands it to no one must not make it.
//!
//! # The rule
//!
//! Such a call loses its receiver when every function that the field can hold is
//! known and none takes the receiver of its call. What the field can hold is asked
//! of the program without the class values of the calls that lose theirs: a
//! call that keeps its receiver opens the static fields of its class, and the calls
//! left are asked again, until none is refused.
//!
//! # Requirements
//!
//! Behavior: the program with the receivers left out is the one that is asked, and
//! `only_sound` of `Called.antt` holds of it: each of those calls runs a function that
//! does not take a receiver. Such a function does the same with one.
//! Type preservation: a call through the field has the field's type either way.

use std::collections::HashSet;

use smelt_hir::{ClosureThis, Symbol};
use smelt_mir::opt::shared_locals::SharedLocals;
use smelt_mir::this_channel::{blocks_read_frame_this, program_reads_receiver, super_method_of};
use smelt_mir::{BodyOwner, Callee, LocalId, Mir, MirBody, Operand, Rvalue, Statement, Terminator};

use super::slot_function_names::{HeldFunction, OwnBody, SlotFunctions};
use crate::untyped_fields::UntypedFields;

/// A call that installs a class as the receiver.
struct ClassCall {
    /// The body that calls.
    body: BodyOwner,
    /// The local with the class value, which nothing else reads.
    receiver: LocalId,
    /// The class.
    class: Symbol,
    /// What is called.
    callee: Operand,
    /// Where that comes from.
    held: HeldFunction,
}

/// Leaves out the receivers of `mir` that no called function takes (module docs).
/// Where nothing reads any, `UnobservedReceiverBind` leaves out all.
pub fn settle_class_receivers(mir: &mut Mir) {
    if !program_reads_receiver(mir) {
        return;
    }
    let mut calls = class_calls(mir);
    if calls.is_empty() {
        return;
    }
    let made: HashSet<_> = calls
        .iter()
        .map(|call| (call.body, call.receiver))
        .collect();
    let records = crate::untyped_records::of(mir);
    let untyped =
        UntypedFields::unless_unread(mir, records, |body, local| made.contains(&(body, local)));
    let mut slots = SlotFunctions::where_untyped(mir, untyped);
    loop {
        let (needless, kept): (Vec<_>, Vec<_>) = calls.into_iter().partition(|call| {
            slots.only_runs(mir, &call.held, |owner| !takes_receiver(mir, owner))
        });
        calls = needless;
        if kept.is_empty() {
            break;
        }
        for call in kept {
            slots.open_class(mir, call.class);
        }
    }
    for call in calls {
        let blocks = match call.body {
            BodyOwner::Function(id) => mir
                .functions
                .get_mut(id.index())
                .map(|function| &mut function.blocks),
            BodyOwner::Closure(id) => mir
                .closures
                .get_mut(id.index())
                .map(|closure| &mut closure.blocks),
        };
        let statements = blocks
            .into_iter()
            .flatten()
            .flat_map(|block| &mut block.statements);
        for value in statements.filter_map(Statement::value_mut) {
            if matches!(value, Rvalue::BindThis { receiver, .. }
                if receiver.local() == Some(call.receiver))
            {
                *value = Rvalue::Use(call.callee.clone());
            }
        }
    }
}

/// The calls of `mir` whose receiver is a class value made for them.
fn class_calls(mir: &Mir) -> Vec<ClassCall> {
    let shared = std::cell::OnceCell::new();
    let mut calls = Vec::new();
    for body in mir.bodies() {
        for value in statement_values(body) {
            let Rvalue::BindThis { callee, receiver } = value else {
                continue;
            };
            let Some((local, class)) = receiver
                .local()
                .and_then(|local| Some((local, made_class(body, local)?)))
            else {
                continue;
            };
            let own = OwnBody::of(mir, body, shared.get_or_init(|| SharedLocals::of(mir)));
            if let Some(held) = HeldFunction::of(mir, &own, body.locals, callee) {
                calls.push(ClassCall {
                    body: body.owner,
                    receiver: local,
                    class,
                    callee: callee.clone(),
                    held,
                });
            }
        }
    }
    calls
}

/// The values that the statements of `body` compute.
fn statement_values(body: MirBody<'_>) -> impl Iterator<Item = &Rvalue> {
    let statements = body.blocks.iter().flat_map(|block| &block.statements);
    statements.filter_map(Statement::value)
}

/// The class whose value `local` holds, where it is read once.
fn made_class(body: MirBody<'_>, local: LocalId) -> Option<Symbol> {
    let made = body.blocks.iter().flat_map(|block| &block.statements);
    let class = made
        .filter(|statement| statement.defs() == Some(local))
        .find_map(|statement| match statement.value() {
            Some(Rvalue::ClassValue { class, .. }) => Some(*class),
            _ => None,
        })?;
    body.view().is_single_use_temp(local).then_some(class)
}

/// Whether a call of `owner` hands its receiver to code that asks for it. An arrow
/// has the `this` of the code around it, and the wrapper of a function item leaves
/// the receiver to the item.
fn takes_receiver(mir: &Mir, owner: BodyOwner) -> bool {
    let Some(body) = mir.body(owner) else {
        return true;
    };
    let binding = match owner {
        BodyOwner::Function(_) => ClosureThis::Own,
        BodyOwner::Closure(id) => {
            let Some(closure) = mir.closure(id) else {
                return true;
            };
            // `super.method` runs on the instance that its call names. A class is
            // none, so no output shows this until a method runs on a receiver that
            // is no instance (`this: any`); it then has to be there.
            if super_method_of(mir, closure).is_some() {
                return true;
            }
            closure.this_binding
        }
    };
    match binding {
        ClosureThis::Lexical => false,
        ClosureThis::Own | ClosureThis::Constructor | ClosureThis::MadeClass => {
            blocks_read_frame_this(mir, body.blocks)
        }
        ClosureThis::Forwarded => body.blocks.iter().any(|block| match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Static(item, _),
                ..
            }) => takes_receiver(mir, BodyOwner::Function(*item)),
            Some(Terminator::Call { .. }) => true,
            _ => false,
        }),
    }
}
