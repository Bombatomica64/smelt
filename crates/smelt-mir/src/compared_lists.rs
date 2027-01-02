//! Lists that are made, compared once, and gone.
//!
//! ```ts
//! expect(chunk(xs, 2)).toEqual([[1, 2], [3]]);
//! ```
//!
//! `chunk` answers an array of erased elements, and the comparison reads it at
//! `number[][]`. A list at another element type is the same array, so codegen
//! links the two (`list_links` in the codegen crate): a write to either is read
//! through the other. Here no write can happen. The converted list is a
//! temporary that one operation reads, nothing between its definition and that
//! operation writes a list or runs source code, and the operation answers a
//! primitive, which holds none of the list's elements. The conversion can copy
//! the elements, as a hand-written port would.
//!
//! A dictionary of lists is the same case. `groupBy(xs, f)` answers a record of
//! erased arrays, `expect(groupBy(xs, f)).toEqual({ a: [1] })` reads it at
//! `Record<string, number[]>`, and the lists inside are gone with it.
//!
//! [`lists_only_compared`] finds these temporaries. Its rule, for a list or a
//! dictionary `t` assigned once and read once:
//!
//! 1. the read is an operation that only looks at `t`'s elements, keeps no
//!    handle on it, runs no source code and cannot throw
//!    ([`element_only_consumer`]), into a local of a primitive type;
//!    Passing `t` on to a name of the same type that is itself read once, as in
//!    `const result = chunk(xs, 2)`, is not the read: the name's read is;
//! 2. `t` is assigned earlier in the block of the read, or by the call that
//!    goes on to that block, which nothing else enters;
//! 3. every statement between the two builds a list, a tuple or an object out of values
//!    that need no conversion which could run source code
//!    ([`builds_only`]).
//!
//! # Requirements
//!
//! Behaviour: the operation reads the elements the array has when it runs,
//! because the array is the same at both points (`proofs/src/Compared.antt`,
//! `compared_sound`). Neither list is named afterwards, so no one can tell the
//! copy from the array.
//!
//! Type preservation: every local keeps its type; the answer only says that the
//! conversion needs no way back to the erased elements, so fewer are written.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Type, TypeId, TypeInterner};

use crate::opt::element_only_consumer;
use crate::program_code::{ProgramCode, Scope};
use crate::{Body, LocalDecl, LocalId, LocalKind, Operand, Place, Rvalue, Statement, Terminator};

/// The list and dictionary locals of `body` that are only compared; see the
/// module docs.
#[must_use]
pub fn lists_only_compared(
    body: Body<'_>,
    scope: Scope<'_>,
    code: &ProgramCode,
) -> HashSet<LocalId> {
    let types = scope.types;
    let assigned = body.assignment_counts();
    let read = body.read_counts();
    let once = |local: LocalId| {
        assigned.get(&local) == Some(&1)
            && read.get(&local) == Some(&1)
            && body
                .local_decl(local)
                .is_some_and(|decl| !matches!(decl.kind, LocalKind::Param { .. }))
    };
    // `result = move t`: the list goes on under another name.
    let mut handed_on = Vec::new();
    // How many edges enter each block (the body itself enters the first), and
    // the local each call assigns before it goes on to its block.
    let mut entries = vec![0_usize; body.blocks.len()];
    if let Some(first) = entries.first_mut() {
        *first = 1;
    }
    let mut called = HashMap::new();
    for block in body.blocks {
        for entered in block.terminator.iter().flat_map(Terminator::successors) {
            if let Some(count) = usize::try_from(entered.0)
                .ok()
                .and_then(|index| entries.get_mut(index))
            {
                *count = count.saturating_add(1);
            }
        }
        if let Some(Terminator::Call { dest, target, .. }) = &block.terminator
            && let Ok(index) = usize::try_from(target.0)
        {
            called.insert(index, *dest);
        }
    }
    let mut found = HashSet::new();
    for (index, block) in body.blocks.iter().enumerate() {
        // The locals assigned so far with nothing but building since. A call
        // assigns before its block only where no other edge enters it: a loop
        // back to the block would read the list again after its own writes.
        let mut unwritten = HashSet::new();
        if entries.get(index) == Some(&1) {
            unwritten.extend(called.get(&index).copied());
        }
        for statement in &block.statements {
            if let Statement::Assign { dest, .. } = statement
                && is_primitive(body.locals, *dest, types)
            {
                found.extend(unwritten.iter().copied().filter(|list| {
                    once(*list)
                        && local_ty(body.locals, *list).is_some_and(|ty| {
                            matches!(types.get(ty), Some(Type::List(_) | Type::Dict(..)))
                        })
                        && element_only_consumer(scope, code, statement, *list)
                }));
            }
            if let Statement::Assign {
                dest,
                value:
                    Rvalue::Use(Operand::Copy(Place::Local(list)) | Operand::Move(Place::Local(list))),
            } = statement
                && unwritten.contains(list)
                && once(*list)
                && local_ty(body.locals, *list) == local_ty(body.locals, *dest)
            {
                handed_on.push((*list, *dest));
            }
            if !builds_only(body.locals, statement, types) {
                unwritten.clear();
            }
            if let Statement::Assign { dest, .. } = statement {
                unwritten.insert(*dest);
            }
        }
    }
    // Backwards, so a chain of names is followed to its first.
    for (list, name) in handed_on.into_iter().rev() {
        if found.contains(&name) {
            found.insert(list);
        }
    }
    found
}

/// Whether `statement` only builds a value: a list, a tuple or an object literal whose items are
/// constants, values of the item type itself, or values of types that convert
/// without running source code ([`converts_quietly`]).
fn builds_only(locals: &[LocalDecl], statement: &Statement, types: &TypeInterner) -> bool {
    let (dest, value) = match statement {
        Statement::StorageLive(_) => return true,
        Statement::Assign { dest, value } => (*dest, value),
        Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. } => return false,
    };
    let dest_ty = local_ty(locals, dest).and_then(|ty| types.get(ty));
    let quiet = |operand: &Operand, slot: Option<TypeId>| match operand {
        Operand::Const(_) => true,
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            local_ty(locals, *local)
                .is_some_and(|ty| Some(ty) == slot || converts_quietly(types, ty))
        }
        // A field or an index read may run a getter.
        Operand::Copy(_) | Operand::Move(_) => false,
    };
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation counts as building only when it is listed here"
    )]
    match value {
        Rvalue::Use(operand) => quiet(operand, local_ty(locals, dest)),
        Rvalue::List(items) => {
            let slot = match dest_ty {
                Some(Type::List(item)) => Some(*item),
                _ => None,
            };
            items.iter().all(|item| quiet(item, slot))
        }
        Rvalue::Tuple(items) => items.iter().all(|item| quiet(item, None)),
        // An object literal: a key converts to a property key, and a value to
        // the type of the dictionary's values.
        Rvalue::Dict(entries) => {
            let slot = match dest_ty {
                Some(Type::Dict(_, item)) => Some(*item),
                _ => None,
            };
            entries
                .iter()
                .all(|(key, item)| quiet(key, None) && quiet(item, slot))
        }
        Rvalue::Struct { fields, .. } => fields.iter().all(|(_, item)| quiet(item, None)),
        _ => false,
    }
}

/// Whether a value of type `ty` converts to any slot without running source
/// code: a primitive, a symbol included, or lists, tuples and optionals of them. An object may
/// have a getter, an erased value may be an object, and a function is code.
fn converts_quietly(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(
            Type::Bool | Type::Int | Type::Float | Type::String | Type::Symbol | Type::None(_),
        ) => true,
        Some(held @ (Type::List(_) | Type::Tuple(_) | Type::Optional(..))) => {
            held.children().all(|child| converts_quietly(types, child))
        }
        _ => false,
    }
}

/// Whether `local` holds a primitive, which keeps nothing of a list it was
/// computed from.
fn is_primitive(locals: &[LocalDecl], local: LocalId, types: &TypeInterner) -> bool {
    matches!(
        local_ty(locals, local).and_then(|ty| types.get(ty)),
        Some(Type::Bool | Type::Int | Type::Float | Type::String)
    )
}

/// The type of `local`, if it is declared.
fn local_ty(locals: &[LocalDecl], local: LocalId) -> Option<TypeId> {
    locals
        .get(usize::try_from(local.0).ok()?)
        .map(|decl| decl.ty)
}
