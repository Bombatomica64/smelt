//! Putting checks that can throw before a statement of a finished body.
//!
//! A check is a call terminator, so the block is split where it goes: the
//! statements before the position stay, each check continues into the next
//! block, and the last block holds the rest of the original one.

use crate::{
    BasicBlock, BlockId, Callee, ExceptionHandler, LocalId, Rvalue, Statement, Terminator,
};

/// One check to insert: the operation, and the unit temporary it answers into.
pub(super) struct Check {
    /// The fallible operation.
    pub(super) op: Rvalue,
    /// Where its `()` goes.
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
            span,
        });
        block_mut(blocks, current)?.terminator = Some(Terminator::Call {
            callee: Callee::Op(Box::new(check.op), None),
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

/// The block at `id`.
fn block_mut(blocks: &mut [BasicBlock], id: BlockId) -> Result<&mut BasicBlock, String> {
    blocks
        .get_mut(id.index())
        .ok_or_else(|| format!("block {} is out of range", id.0))
}
