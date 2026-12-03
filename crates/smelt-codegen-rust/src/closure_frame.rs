//! Whether a closure value stays in the frame that creates it.
//!
//! A closure value that is only ever *called* where it is built (and copied
//! between the locals holding it) is never held by a heap value, so it cannot
//! outlive its frame. Two analyses rest on that one fact:
//!
//! * W7 (`docs/design/memory.md` §2): a self-recursive closure that stays in its
//!   frame may capture its own binding weakly
//!   (`FunctionEmitter::closure_capture_is_non_escaping_self_reference`);
//! * the cycle plan (`crate::cycle_collection`): a closure that stays in its frame
//!   is on no reference cycle that outlives the frame, so its captures add no
//!   edge to the program's type graph.
//!
//! `MirClosure::escapes` alone does not answer it: it marks a closure that is
//! RETURNED. One pushed into a list, stored in a field or passed to a function
//! leaves the frame just as well.

#![expect(
    clippy::redundant_pub_crate,
    reason = "shared by the W7 capture analysis and the cycle plan"
)]

use smelt_mir::{
    BasicBlock, Callee, LocalId, Mir, MirClosure, Operand, Place, Rvalue, Statement, Terminator,
};

/// The locals of `frame` a definition of `closure` is assigned to. MIR builds
/// a closure into a temporary and then copies it into its binding
/// (`_smelt_tmp_N = Closure{..}; f = _smelt_tmp_N;`). Closure identity is by
/// pointer: both references come out of `mir.closures`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only a closure definition holds the closure; every other statement does not"
)]
pub(crate) fn closure_holders(
    mir: &Mir,
    frame: &[BasicBlock],
    closure: &MirClosure,
) -> Vec<LocalId> {
    frame
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| match statement {
            Statement::Assign {
                dest,
                value: Rvalue::Closure { id, .. },
            } if defines(mir, *id, closure) => Some(*dest),
            _ => None,
        })
        .collect()
}

/// Whether `closure`'s value stays in `frame`. `names` accepts every local of
/// `frame` that may hold the value (its holders and the binding they are
/// copied into). In `frame` each read of a name must be a call of it, a copy
/// between names, the closure's own definition capturing it, or the
/// temporal-dead-zone check; inside the closure, each capture of a name must
/// only be called or captured by a closure that call creates (which runs while
/// the call does).
pub(crate) fn closure_stays_in_frame(
    mir: &Mir,
    frame: &[BasicBlock],
    closure: &MirClosure,
    names: &dyn Fn(LocalId) -> bool,
) -> bool {
    if closure.escapes || !only_called(mir, frame, closure, names, Body::Frame) {
        return false;
    }
    closure
        .captures
        .iter()
        .filter(|capture| names(capture.source_local))
        .filter_map(|capture| capture.target_local)
        .all(|inner| {
            only_called(
                mir,
                &closure.blocks,
                closure,
                &|local| local == inner,
                Body::Own,
            )
        })
}

/// Which body [`only_called`] scans.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Body {
    /// The frame that defines the closure.
    Frame,
    /// The closure's own body.
    Own,
}

/// Whether `id` names `closure` in `mir`'s closure table.
fn defines(mir: &Mir, id: smelt_mir::ClosureId, closure: &MirClosure) -> bool {
    usize::try_from(id.0)
        .ok()
        .and_then(|index| mir.closures.get(index))
        .is_some_and(|candidate| std::ptr::eq(candidate, closure))
}

/// Whether every read of a local `is_name` accepts in `blocks` is an allowed
/// one (see [`closure_stays_in_frame`]).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "use classifier: the listed statement and operand shapes are the allowed reads; every other shape disqualifies"
)]
fn only_called(
    mir: &Mir,
    blocks: &[BasicBlock],
    closure: &MirClosure,
    is_name: &dyn Fn(LocalId) -> bool,
    body: Body,
) -> bool {
    blocks.iter().all(|block| {
        let statements_ok = block.statements.iter().all(|statement| {
            if !statement_reads_any(statement, is_name) {
                return true;
            }
            match statement {
                // A copy between the binding and a temporary holding it.
                Statement::Assign {
                    dest,
                    value:
                        Rvalue::Use(
                            Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
                        ),
                } => body == Body::Frame && is_name(*dest) && is_name(*source),
                // In the closure's own body: a nested closure created during a
                // call (a callback handed to `flatMap`, `next` in Hono's
                // `compose`), which runs while that call, or the async body
                // keeping the cell alive, is running.
                Statement::Assign {
                    value: Rvalue::Closure { .. },
                    ..
                } if body == Body::Own => true,
                // In the frame: the closure's own definition, capturing its
                // binding. Any other closure capturing it could outlive the frame.
                Statement::Assign {
                    value: Rvalue::Closure { id, .. },
                    ..
                } => defines(mir, *id, closure),
                // A call of it, with nothing else reading it (an argument would
                // hand the closure on).
                Statement::Assign {
                    value:
                        Rvalue::ClosureCall { callee, .. }
                        | Rvalue::ClosureCallSpread { callee, .. }
                        | Rvalue::ClosureCallRest { callee, .. },
                    ..
                } => {
                    matches!(callee, Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) if is_name(*local))
                        && statement_name_reads(statement, is_name) == 1
                }
                _ => false,
            }
        });
        let terminator_ok = match &block.terminator {
            Some(Terminator::Call {
                callee:
                    Callee::Indirect(
                        Operand::Copy(Place::Local(callee)) | Operand::Move(Place::Local(callee)),
                    ),
                args,
                ..
            }) if is_name(*callee) => !args.iter().any(|arg| operand_reads_any(arg, is_name)),
            // The temporal-dead-zone check before a read: it inspects the
            // binding and hands nothing on.
            Some(Terminator::Call {
                callee: Callee::Op(op, _),
                ..
            }) if matches!(**op, Rvalue::BindingCheck { .. }) => true,
            Some(terminator) => !terminator_reads_any(terminator, is_name),
            None => true,
        };
        statements_ok && terminator_ok
    })
}

/// Whether `statement` reads a local `is_name` accepts (through any projection).
fn statement_reads_any(statement: &Statement, is_name: &dyn Fn(LocalId) -> bool) -> bool {
    statement_name_reads(statement, is_name) > 0
}

/// How many reads of a local `is_name` accepts `statement` makes.
fn statement_name_reads(statement: &Statement, is_name: &dyn Fn(LocalId) -> bool) -> usize {
    let mut reads = 0usize;
    statement.read_locals(|local| {
        if is_name(local) {
            reads = reads.saturating_add(1);
        }
    });
    reads
}

/// Whether `operand` reads a local `is_name` accepts (through any projection).
fn operand_reads_any(operand: &Operand, is_name: &dyn Fn(LocalId) -> bool) -> bool {
    let mut hit = false;
    operand.read_locals(&mut |local| hit |= is_name(local));
    hit
}

/// Whether `terminator` reads a local `is_name` accepts (through any projection).
fn terminator_reads_any(terminator: &Terminator, is_name: &dyn Fn(LocalId) -> bool) -> bool {
    let mut hit = false;
    terminator.read_locals(|local| hit |= is_name(local));
    hit
}
