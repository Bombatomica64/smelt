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
    BasicBlock, BlockId, BodyOwner, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand, Place,
    Rvalue, Statement, Terminator,
};

/// See the module docs. Runs once, before every other pass, on the loops as
/// lowering builds them.
#[derive(Debug, Default)]
pub struct MethodWalkBound;

impl Pass for MethodWalkBound {
    /// The source reads the length once; the loop lowering builds does not.
    fn is_required(&self) -> bool {
        true
    }

    fn run(&self, mir: &mut Mir) -> bool {
        let walks = method_walks_that_write(mir);
        for function in &mut mir.functions {
            let key = BodyOwner::Function(function.id);
            for walk in walks.iter().filter(|walk| walk.body == key) {
                bound(&mut function.locals, &mut function.blocks, walk.header);
            }
            clear_marks(&mut function.blocks);
        }
        for closure in &mut mir.closures {
            let key = BodyOwner::Closure(closure.id);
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

/// Give the loop at `header` the starting length as a second bound: a block of
/// its own between the header and the body, so each test stands on its own exit.
fn bound(locals: &mut Vec<LocalDecl>, blocks: &mut Vec<BasicBlock>, header: BlockId) {
    let Some(head) = blocks.iter().find(|block| block.id == header) else {
        return;
    };
    let Some((length, more, index)) = header_parts(head) else {
        return;
    };
    let Some(walked) = head.statements.first().and_then(Statement::value).cloned() else {
        return;
    };
    let Some(test) = head.terminator.clone() else {
        return;
    };
    let span = head.span;
    let Some(start_block) = blocks
        .iter()
        .map(|block| block.id.0)
        .max()
        .and_then(|last| last.checked_add(1))
        .map(BlockId)
    else {
        return;
    };
    let (Some(start_length), Some(in_starting)) =
        (push_temp(locals, length), push_temp(locals, more))
    else {
        return;
    };
    let mut start_test = test;
    let Terminator::Switch { cond, .. } = &mut start_test else {
        return;
    };
    *cond = Operand::Copy(Place::Local(in_starting));
    for block in blocks.iter_mut() {
        if block.id == header {
            if let Some(Terminator::Switch { then_block, .. }) = &mut block.terminator {
                *then_block = start_block;
            }
        } else if enters(block, header, index) {
            block.statements.push(Statement::Assign {
                dest: start_length,
                value: walked.clone(),
            });
        }
    }
    blocks.push(BasicBlock {
        id: start_block,
        statements: vec![Statement::Assign {
            dest: in_starting,
            value: Rvalue::Binary {
                op: BinOp::Lt,
                lhs: Operand::Copy(Place::Local(index)),
                rhs: Operand::Copy(Place::Local(start_length)),
            },
        }],
        terminator: Some(start_test),
        method_walk: false,
        span,
    });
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
