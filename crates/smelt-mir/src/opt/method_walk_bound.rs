//! Stop `xs.forEach(..)` at the length the list had when it started.
//!
//! Lowering walks the list with a loop that reads the length on every turn.
//! JavaScript reads it once, so an element the body adds is never visited, and
//! an index the body removed is skipped. A hand-written port keeps the starting
//! length only where the body can add to the list:
//!
//! ```text
//! let start = xs.len(); let mut i = 0;
//! while i < xs.len() && i < start { .. }
//! ```
//!
//! The live length stays in the condition: nothing runs between one skipped
//! index and the next, so once the index passes the live length the walk is
//! over. Every other loop keeps its one test
//! ([`crate::list_borrow::method_walks_that_write`]).

use smelt_hir::BinOp;

use super::Pass;
use crate::list_borrow::method_walks_that_write;
use crate::{
    BasicBlock, BlockId, BodyKey, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand, Place,
    Rvalue, Statement, Terminator,
};

/// See the module docs. Runs once, before every other pass, on the loops as
/// lowering builds them.
#[derive(Debug, Default)]
pub struct MethodWalkBound;

impl Pass for MethodWalkBound {
    fn run(&self, mir: &mut Mir) -> bool {
        let walks = method_walks_that_write(mir);
        for function in &mut mir.functions {
            let key = BodyKey::Function(function.id);
            for walk in walks.iter().filter(|walk| walk.body == key) {
                bound(&mut function.locals, &mut function.blocks, walk.header);
            }
            clear_marks(&mut function.blocks);
        }
        for closure in &mut mir.closures {
            let key = BodyKey::Closure(closure.id);
            for walk in walks.iter().filter(|walk| walk.body == key) {
                bound(&mut closure.locals, &mut closure.blocks, walk.header);
            }
            clear_marks(&mut closure.blocks);
        }
        !walks.is_empty()
    }
}

/// Forget which loops array methods walk with: the marks are settled.
fn clear_marks(blocks: &mut [BasicBlock]) {
    for block in blocks {
        block.method_walk = false;
    }
}

/// Give the loop at `header` the starting length as a second bound.
fn bound(locals: &mut Vec<LocalDecl>, blocks: &mut [BasicBlock], header: BlockId) {
    let Some((length, more, index)) = blocks
        .iter()
        .find(|block| block.id == header)
        .and_then(header_parts)
    else {
        return;
    };
    let start = push_temp(locals, length);
    let in_list = push_temp(locals, more);
    let in_start = push_temp(locals, more);
    let (Some(start_length), Some(in_live), Some(in_starting)) = (start, in_list, in_start) else {
        return;
    };
    let read = |local: LocalId| Operand::Copy(Place::Local(local));
    let Some(walked) = blocks
        .iter()
        .find(|block| block.id == header)
        .and_then(|block| block.statements.first()?.value().cloned())
    else {
        return;
    };
    for block in blocks {
        if block.id == header {
            block.statements.pop();
            block.statements.extend([
                Statement::Assign {
                    dest: in_live,
                    value: Rvalue::Binary {
                        op: BinOp::Lt,
                        lhs: read(index),
                        rhs: read(length),
                    },
                },
                Statement::Assign {
                    dest: in_starting,
                    value: Rvalue::Binary {
                        op: BinOp::Lt,
                        lhs: read(index),
                        rhs: read(start_length),
                    },
                },
                Statement::Assign {
                    dest: more,
                    value: Rvalue::Binary {
                        op: BinOp::And,
                        lhs: read(in_live),
                        rhs: read(in_starting),
                    },
                },
            ]);
        } else if enters(block, header, index) {
            block.statements.push(Statement::Assign {
                dest: start_length,
                value: walked.clone(),
            });
        }
    }
}

/// The length, the condition and the index of a loop's header.
type HeaderParts = (LocalId, LocalId, LocalId);

/// The parts of the header lowering builds:
/// `length = len(list); more = index < length`.
fn header_parts(header: &BasicBlock) -> Option<HeaderParts> {
    let [
        Statement::Assign { dest: length, .. },
        Statement::Assign {
            dest: more,
            value: Rvalue::Binary {
                op: BinOp::Lt, lhs, ..
            },
        },
    ] = header.statements.as_slice()
    else {
        return None;
    };
    Some((*length, *more, lhs.local()?))
}

/// Whether `block` enters the loop at `header` from outside: it starts the
/// index there, where the loop's own latch advances it.
fn enters(block: &BasicBlock, header: BlockId, index: LocalId) -> bool {
    matches!(block.terminator, Some(Terminator::Goto(target)) if target == header)
        && block
            .statements
            .iter()
            .any(|statement| matches!(statement, Statement::Assign { dest, .. } if *dest == index))
}

/// A new temporary declared as `like` is.
fn push_temp(locals: &mut Vec<LocalDecl>, like: LocalId) -> Option<LocalId> {
    let declared = locals.get(like.index())?.clone();
    let id = LocalId(u32::try_from(locals.len()).ok()?);
    locals.push(LocalDecl {
        kind: LocalKind::Temp,
        init: LocalInit::Definite,
        ..declared
    });
    Some(id)
}
