//! Calls through a record slot whose argument list is erased.
//!
//! The frontend writes a call through a slot at the record's instance: with
//! `type Handle<A extends any[]> = { call: (...args: A) => void }` and `h:
//! Handle<[number, string]>`, `h.call(1, "x")` passes two arguments. When the
//! record cannot keep `A` ([`crate::argument_lists`]), the slot takes one rest
//! list instead, and each such call has to build it:
//!
//! ```text
//! %4 = closure_call copy %0.call(1.0, "x")
//! ```
//!
//! becomes
//!
//! ```text
//! %5 = [1.0, "x"]
//! %4 = closure_call copy %0.call(move %5)
//! ```
//!
//! A call at an instance that binds the list to nothing, or to a list, passes
//! one list already and stays. The arguments are read where they were, in the
//! same order: the new statement comes right before the call.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the pass is run by the argument-list settlement"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId, TypeInterner};
use smelt_mir::{
    BasicBlock, Callee, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// A slot whose argument list is erased.
struct ErasedSlot {
    /// Where the list is among the record's type arguments.
    argument: usize,
    /// Where the rest list is among the slot's parameters.
    rest: usize,
}

/// The erased slots, by record and field.
type ErasedSlots = HashMap<(Symbol, Symbol), ErasedSlot>;

/// Pack the arguments of each call through a record slot whose argument list is
/// in `erased` (see the module docs). Runs before the types are rewritten:
/// `rest_list` is the type the lists become.
pub(crate) fn pack_erased_slot_calls(mir: &mut Mir, erased: &HashSet<Symbol>, rest_list: TypeId) {
    let slots = erased_slots(mir, erased);
    if slots.is_empty() {
        return;
    }
    let types = &mir.types;
    for function in &mut mir.functions {
        pack_calls(
            (types, &slots, rest_list),
            &mut function.locals,
            &mut function.blocks,
        );
    }
    for closure in &mut mir.closures {
        pack_calls(
            (types, &slots, rest_list),
            &mut closure.locals,
            &mut closure.blocks,
        );
    }
}

/// The slots of `mir`'s records that take an argument list in `erased`.
fn erased_slots(mir: &Mir, erased: &HashSet<Symbol>) -> ErasedSlots {
    let mut slots = HashMap::new();
    for interface in &mir.interfaces {
        for field in &interface.fields {
            let Some(Type::Function(function)) = mir.types.get(field.ty) else {
                continue;
            };
            let Some((rest, list)) = crate::generic_bindings::argument_list_slot(mir, function)
            else {
                continue;
            };
            let position = interface
                .type_params
                .iter()
                .position(|param| param.name == list && erased.contains(&list));
            if let Some(argument) = position {
                slots.insert((interface.name, field.name), ErasedSlot { argument, rest });
            }
        }
    }
    slots
}

/// Pack the calls of one body.
fn pack_calls(
    (types, slots, rest_list): (&TypeInterner, &ErasedSlots, TypeId),
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
) {
    for block in blocks {
        let mut statements = Vec::with_capacity(block.statements.len());
        for mut statement in std::mem::take(&mut block.statements) {
            if let Some(Rvalue::ClosureCall { callee, args }) = statement.value_mut() {
                let packed = positional_slot(types, slots, locals, callee)
                    .and_then(|slot| pack(args, slot.rest, locals, rest_list));
                statements.extend(packed);
            }
            statements.push(statement);
        }
        if let Some(Terminator::Call {
            callee: Callee::Indirect(callee),
            args,
            ..
        }) = &mut block.terminator
        {
            let packed = positional_slot(types, slots, locals, callee)
                .and_then(|slot| pack(args, slot.rest, locals, rest_list));
            statements.extend(packed);
        }
        block.statements = statements;
    }
}

/// The erased slot `callee` reads off a record that binds its list to a tuple.
fn positional_slot<'slots>(
    types: &TypeInterner,
    slots: &'slots ErasedSlots,
    locals: &[LocalDecl],
    callee: &Operand,
) -> Option<&'slots ErasedSlot> {
    let Some(Place::Field { base, field }) = callee.place() else {
        return None;
    };
    let record = locals.get(usize::try_from(base.0).ok()?)?.ty;
    let Type::Class { name, args } = types.get(record)? else {
        return None;
    };
    let slot = slots.get(&(*name, *field))?;
    matches!(types.get(*args.get(slot.argument)?), Some(Type::Tuple(_))).then_some(slot)
}

/// Replace the arguments from `rest` on by one list, built by the statement
/// this answers.
fn pack(
    args: &mut Vec<Operand>,
    rest: usize,
    locals: &mut Vec<LocalDecl>,
    rest_list: TypeId,
) -> Option<Statement> {
    let list = LocalId(u32::try_from(locals.len()).ok()?);
    let span = locals.first()?.span;
    let items = args.split_off(rest.min(args.len()));
    locals.push(LocalDecl {
        ty: rest_list,
        kind: LocalKind::Temp,
        span,
        init: LocalInit::Definite,
    });
    args.push(Operand::Move(Place::Local(list)));
    Some(Statement::Assign {
        dest: list,
        value: Rvalue::List(items),
    })
}
