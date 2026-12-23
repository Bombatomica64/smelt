//! Locals that may hold a list element that is not there.
//!
//! `const last = items[i]` with `items: T[]` is typed `T`, yet JavaScript
//! answers `undefined` when `i` is past the end. A typed list has no such `T`
//! to give and reads its element type's default, while an erased list reads
//! `undefined`. What a typed read past the end should be is undecided
//! (`docs/null-and-undefined.md`, "Open"), so a rule that makes a function
//! generic asks here first and leaves such a function as it was.
//!
//! A read is known to find its element when it opens the block entered only by
//! the true edge of `i < items.length`: what `for (const item of items)` and a
//! counted loop lower to. Any other read may miss, which costs a function its
//! type parameter and never a wrong answer.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the rule is shared with the lifting and the implicit generics"
)]

use std::collections::HashSet;

use smelt_hir::{BinOp, IntWidth, Type, TypeId};
use smelt_mir::{
    BasicBlock, BlockId, LocalDecl, LocalId, Mir, MirClosure, NegativeIndex, Operand, Place,
    Rvalue, Statement, Terminator,
};

use crate::id_index;

/// The locals of a body that may hold the element of a list read past its end,
/// directly or copied from another such local. `captured` are the ones a
/// closure's body gets from outside ([`captured_missing`]).
pub(crate) fn maybe_missing_elements(
    mir: &Mir,
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    captured: HashSet<LocalId>,
) -> HashSet<LocalId> {
    let mut missing = captured;
    let mut copies = Vec::new();
    for block in blocks {
        let guard = entering_guard(mir, locals, blocks, block.id);
        let mut opens_block = true;
        for statement in &block.statements {
            let Statement::Assign { dest, value } = statement else {
                opens_block &= matches!(statement, Statement::StorageLive(_));
                continue;
            };
            if let Rvalue::Use(read) = value {
                if let Some(Place::Local(source)) = read.place() {
                    copies.push((*source, *dest));
                } else if let Some((list, index)) = list_element(mir, locals, read)
                    && !(opens_block && guard.is_some() && guard == index.map(|slot| (slot, list)))
                {
                    missing.insert(*dest);
                }
            }
            opens_block = false;
        }
    }
    loop {
        let known = missing.len();
        for (source, dest) in &copies {
            if missing.contains(source) {
                missing.insert(*dest);
            }
        }
        if missing.len() == known {
            return missing;
        }
    }
}

/// The locals of `closure`'s body that hold one of the `missing` locals of the
/// body that creates it.
pub(crate) fn captured_missing(
    closure: &MirClosure,
    missing: &HashSet<LocalId>,
) -> HashSet<LocalId> {
    closure
        .captures
        .iter()
        .filter(|capture| missing.contains(&capture.source_local))
        .filter_map(|capture| capture.target_local)
        .collect()
}

/// The list and the index local of a JavaScript element read `list[index]`.
/// Python's read raises past the end, so it always finds its element.
fn list_element(
    mir: &Mir,
    locals: &[LocalDecl],
    read: &Operand,
) -> Option<(LocalId, Option<LocalId>)> {
    let Place::Index {
        base,
        index,
        negative: NegativeIndex::OutOfRange,
        ..
    } = read.place()?
    else {
        return None;
    };
    let is_list = matches!(
        mir.types.get(local_type(locals, *base)?),
        Some(Type::List(_))
    );
    is_list.then(|| (*base, whole_local(index)))
}

/// `(index, list)` when the only way into `target` is the true edge of
/// `index < list.length`, computed in the block that branches on it, with an
/// index that is never negative or fractional.
fn entering_guard(
    mir: &Mir,
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    target: BlockId,
) -> Option<(LocalId, LocalId)> {
    let mut entries = blocks.iter().filter(|block| {
        block
            .terminator
            .as_ref()
            .is_some_and(|end| end.successors().contains(&target))
    });
    let from = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    let Some(Terminator::Switch {
        cond,
        then_block,
        else_block,
    }) = &from.terminator
    else {
        return None;
    };
    if *then_block != target || *else_block == target {
        return None;
    }
    let [
        Statement::Assign {
            dest: length,
            value: Rvalue::Len { operand: list },
        },
        Statement::Assign {
            dest: test,
            value:
                Rvalue::Binary {
                    op: BinOp::Lt,
                    lhs,
                    rhs,
                },
        },
    ] = from.statements.last_chunk()?
    else {
        return None;
    };
    let compares = whole_local(cond) == Some(*test) && whole_local(rhs) == Some(*length);
    let index = whole_local(lhs)?;
    let counts = matches!(
        mir.types.get(local_type(locals, index)?),
        Some(Type::FixedInt(IntWidth::Usize))
    );
    (compares && counts).then_some((index, whole_local(list)?))
}

/// The declared type of `local`.
fn local_type(locals: &[LocalDecl], local: LocalId) -> Option<TypeId> {
    let slot = id_index(local.0, "local index does not fit usize").ok()?;
    locals.get(slot).map(|decl| decl.ty)
}

/// The local `operand` reads whole.
fn whole_local(operand: &Operand) -> Option<LocalId> {
    match operand.place()? {
        Place::Local(local) => Some(*local),
        Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => None,
    }
}
