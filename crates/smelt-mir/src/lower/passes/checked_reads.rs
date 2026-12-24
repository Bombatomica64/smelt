//! Putting checks that can throw before a statement of a finished body.
//!
//! A check is a call terminator, so the block is split where it goes: the
//! statements before the position stay, each check continues into the next
//! block, and the last block holds the rest of the original one.

use std::collections::HashSet;

use smelt_hir::{Span, TypeId};

use crate::{
    BasicBlock, BlockId, Callee, ExceptionHandler, LocalDecl, LocalId, LocalInit, LocalKind,
    Operand, Place, Rvalue, Statement, Terminator,
};

use super::super::scope::HandlerMarks;

/// One check to insert: the operation, and the temporary it answers into.
pub(super) struct Check {
    /// The fallible operation.
    pub(super) op: Rvalue,
    /// The type it answers, or `None` for one that answers nothing.
    pub(super) ty: Option<TypeId>,
    /// Where its answer (or `()`) goes.
    pub(super) dest: LocalId,
}

/// Runs `checks` in order before statement `position` of `block` (the statement
/// count: before the terminator), a throw of any going to `unwind`. Answers the
/// block now holding what followed the position.
///
/// # Errors
///
/// `block` is out of range, or the body has too many blocks.
pub(super) fn insert_checks(
    blocks: &mut Vec<BasicBlock>,
    block: BlockId,
    position: usize,
    checks: impl IntoIterator<Item = Check>,
    unwind: Option<ExceptionHandler>,
) -> Result<BlockId, String> {
    let split = block_mut(blocks, block)?;
    let span = split.span;
    let rest: Vec<Statement> = split
        .statements
        .split_off(position.min(split.statements.len()));
    let terminator = split.terminator.take();
    let mut current = block;
    for check in checks {
        let next = BlockId(
            u32::try_from(blocks.len()).map_err(|error| format!("too many blocks: {error}"))?,
        );
        blocks.push(BasicBlock {
            id: next,
            statements: Vec::new(),
            terminator: None,
            method_walk: false,
            span,
        });
        block_mut(blocks, current)?.terminator = Some(Terminator::Call {
            callee: Callee::Op(Box::new(check.op), check.ty),
            args: Vec::new(),
            dest: check.dest,
            target: next,
            unwind,
        });
        current = next;
    }
    let tail = block_mut(blocks, current)?;
    tail.statements.extend(rest);
    tail.terminator = terminator;
    Ok(current)
}

/// The locals of a body a call may answer into: those one statement or call
/// defines and no closure captures, which could write them too.
pub(super) fn call_destinations(locals: &[LocalDecl], blocks: &[BasicBlock]) -> HashSet<LocalId> {
    let mut once: HashSet<LocalId> = HashSet::new();
    let mut again: HashSet<LocalId> = HashSet::new();
    let statements = blocks.iter().flat_map(|block| &block.statements);
    let terminators = blocks.iter().filter_map(|block| block.terminator.as_ref());
    for local in statements
        .filter_map(Statement::defs)
        .chain(terminators.filter_map(Terminator::defs))
    {
        if !once.insert(local) {
            again.insert(local);
        }
    }
    for value in blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(Statement::value)
    {
        if let Rvalue::Closure { captures, .. } = value {
            again.extend(captures.iter().filter_map(Operand::local));
        }
    }
    once.retain(|local| {
        !again.contains(local)
            && locals
                .get(local.index())
                .is_some_and(|decl| !matches!(decl.kind, LocalKind::Param { .. }))
    });
    once
}

/// Makes statement `position` of `block`, an assignment to a local, a call whose
/// throw goes to the handler of the position, and keeps `marks` true of the split.
///
/// A call defines a local of its own. One that is not among `call_dests`
/// ([`call_destinations`]) is written elsewhere too, so the call answers into a
/// new temporary of the local's type, and the assignment stays, of that.
///
/// # Errors
///
/// The position holds no such assignment, or the body has too many blocks or
/// locals.
pub(super) fn guard_statement(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut Vec<BasicBlock>,
    marks: &mut HandlerMarks,
    call_dests: &HashSet<LocalId>,
    (block, position): (BlockId, usize),
) -> Result<(), String> {
    let unwind = marks.at(block, position);
    let next =
        BlockId(u32::try_from(blocks.len()).map_err(|error| format!("too many blocks: {error}"))?);
    let split = block_mut(blocks, block)?;
    let span = split.span;
    let mut rest = split
        .statements
        .split_off(position.min(split.statements.len()));
    let Some(Statement::Assign { dest, value }) = rest.first_mut() else {
        return Err(format!(
            "statement {position} of block {} is no assignment",
            block.0
        ));
    };
    let ty = locals
        .get(dest.index())
        .ok_or_else(|| format!("local {} is out of range", dest.0))?
        .ty;
    let stored = !call_dests.contains(dest);
    let answer = if stored {
        push_temp(locals, ty, span)?
    } else {
        *dest
    };
    let guarded = std::mem::replace(value, Rvalue::Use(Operand::Copy(Place::Local(answer))));
    if !stored {
        rest.remove(0);
    }
    let terminator = split.terminator.replace(Terminator::Call {
        callee: Callee::Op(Box::new(guarded), Some(ty)),
        args: Vec::new(),
        dest: answer,
        target: next,
        unwind,
    });
    blocks.push(BasicBlock {
        id: next,
        statements: rest,
        terminator,
        method_walk: false,
        span,
    });
    // The assignment that stays stands where the statement stood.
    let tail_start = if stored {
        position
    } else {
        position.saturating_add(1)
    };
    marks.split(block, tail_start, next.index(), next);
    Ok(())
}

/// Adds a temporary of type `ty`.
///
/// # Errors
///
/// The body has too many locals.
pub(super) fn push_temp(
    locals: &mut Vec<LocalDecl>,
    ty: TypeId,
    span: Span,
) -> Result<LocalId, String> {
    let id =
        LocalId(u32::try_from(locals.len()).map_err(|error| format!("too many locals: {error}"))?);
    locals.push(LocalDecl {
        ty,
        kind: LocalKind::Temp,
        span,
        init: LocalInit::Definite,
    });
    Ok(id)
}

/// The block at `id`.
fn block_mut(blocks: &mut [BasicBlock], id: BlockId) -> Result<&mut BasicBlock, String> {
    blocks
        .get_mut(id.index())
        .ok_or_else(|| format!("block {} is out of range", id.0))
}
