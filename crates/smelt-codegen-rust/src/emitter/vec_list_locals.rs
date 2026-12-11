//! Which list locals are emitted as a plain `Vec<T>` instead of a `SmeltList<T>`.
//!
//! `SmeltList<T>` is a JavaScript array: an identity plus a shared
//! `Rc<RefCell<Vec<T>>>`, so every handle observes every write. A list the
//! function's own frame owns needs none of that. `smelt_mir::list_escape`
//! proves which lists those are ([`EmitContext::frame_owned_lists`]): built
//! fresh in this frame, named by one local at a time, and either never seen
//! outside the frame (`LocalImmutable`/`LocalMutated`) or seen only after a
//! *move* of that local hands the buffer out (`HandedOff`) — the move is the
//! local's last use, so nothing in the frame reads the buffer afterwards.
//!
//! A team porting such a function by hand keeps the elements in a `Vec<T>`
//! and builds the shared array only where it leaves:
//!
//! ```text
//! let mut yes: Vec<f64> = Vec::new();   // was SmeltList::from(vec![])
//! yes.push(x);                          // was yes.borrow_mut().push(x)
//! (SmeltList::from(yes), ...)           // the hand-off
//! ```
//!
//! # Behaviour and type preservation
//!
//! The lowering changes where the elements live, never what any reader sees:
//!
//! * up to the hand-off the frame is the buffer's only observer, so reads and
//!   writes through the `Vec` are exactly the reads and writes the shared
//!   buffer would have answered;
//! * at the hand-off `SmeltList::from(vec)` mints the array the source
//!   publishes; the frame never names the buffer again, so no write can be
//!   lost and no identity can be compared across the two representations;
//! * element types are untouched: a `Vec<T>` holds exactly the `T` the
//!   `SmeltList<T>` held, and the published value has the declared type.
//!
//! # The whitelist
//!
//! Soundness comes from the MIR verdict; this module only decides which of
//! those lists the emitter can *spell* as a `Vec`. It is a whitelist in the
//! style of [`super::typeof_str_locals`]: every definition and every read of
//! the local must be a shape listed here, or the local keeps `SmeltList<T>`.
//! A shape that is not listed (a call argument, an index write, a list
//! method) can only ever lower the count, never reach an emitter that does
//! not know the local is a `Vec`.
//!
//! Definitions:
//! * a list literal (`[]`, `[a, b]`), rendered `vec![..]`;
//! * a move from another accepted local (lowering's chain of temporaries);
//! * any other operation that mints a fresh list (`slice`, `map`,
//!   `Array(n)`, ...), and a plain statically resolved call whose summary
//!   returns a fresh list: rendered as for a shared list, then
//!   `Into::<Vec<_>>::into`, which takes the elements of the one handle.
//!
//! Reads:
//! * the receiver of `push` and of a length read (`Vec` has both);
//! * the base of an element read `xs[i]`, in any position (rendered through
//!   [`super::list_read_expr`], which reads a `Vec` in place);
//! * a hand-off: the moved operand of a `return`, a tuple/list/struct
//!   literal element, a pushed item, or a plain `let`/assignment. The
//!   operand renders `SmeltList::from(xs)`, or the bare `Vec` when the
//!   destination is itself an accepted local.

use std::collections::HashSet;

use smelt_hir::{Type, TypeId};
use smelt_mir::{
    Callee, LocalId, LocalInit, Mir, MirFunction, Operand, Place, Read, Rvalue, Statement,
    Terminator,
};

/// The list locals of `function` to emit as `Vec<T>`.
///
/// `owned` is the MIR verdict ([`super::EmitContext::frame_owned_lists`]);
/// the result is its subset whose every definition and read the emitter can
/// spell against a `Vec`.
pub(super) fn vec_list_locals(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<LocalId>,
) -> HashSet<LocalId> {
    let mut candidates: HashSet<LocalId> = owned
        .iter()
        .copied()
        .filter(|local| is_plain_list_local(mir, function, *local))
        .collect();
    if candidates.is_empty() {
        return candidates;
    }
    // A transfer between two locals is only spelled as a bare move when both
    // are `Vec`s, so dropping one can disqualify another: shrink to a fixed
    // point.
    loop {
        let rejected: HashSet<LocalId> = candidates
            .iter()
            .copied()
            .filter(|local| {
                !every_definition_is_supported(function, *local, &candidates)
                    || !every_read_is_supported(function, *local)
            })
            .collect();
        if rejected.is_empty() {
            return candidates;
        }
        candidates.retain(|local| !rejected.contains(local));
        if candidates.is_empty() {
            return candidates;
        }
    }
}

/// Whether `local` is an ordinary definitely-assigned, non-parameter local of
/// a plain list type (not optional, not erased).
fn is_plain_list_local(mir: &Mir, function: &MirFunction, local: LocalId) -> bool {
    if function.params.contains(&local) {
        return false;
    }
    function
        .locals
        .get(usize::try_from(local.0).unwrap_or(usize::MAX))
        .is_some_and(|decl| decl.init == LocalInit::Definite && is_list_ty(mir, decl.ty))
}

/// Whether `ty` is `Type::List`.
fn is_list_ty(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::List(_)))
}

/// Whether every write of `local` is a list literal or a move from another
/// candidate.
fn every_definition_is_supported(
    function: &MirFunction,
    local: LocalId,
    candidates: &HashSet<LocalId>,
) -> bool {
    for block in &function.blocks {
        for statement in &block.statements {
            let (dest, value) = match statement {
                Statement::Assign { dest, value }
                | Statement::AssignPlace {
                    place: Place::Local(dest),
                    value,
                } => (*dest, value),
                Statement::DictEntryUpdate { current, .. } if *current == local => return false,
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => continue,
            };
            if dest == local && !is_supported_definition(value, candidates) {
                return false;
            }
        }
        match &block.terminator {
            // A statically resolved call with no unwind edge binds its result
            // in one plain statement. The MIR verdict already says the callee
            // hands back a list nothing else holds (its summary's
            // `returns_fresh_list`), so the binding takes its elements.
            Some(Terminator::Call {
                callee: Callee::Static(_),
                dest,
                unwind: None,
                ..
            }) if *dest == local => {}
            Some(Terminator::Call { dest, .. } | Terminator::Await { dest, .. })
                if *dest == local =>
            {
                return false;
            }
            _ => {}
        }
    }
    true
}

/// Whether `value` is a definition the emitter spells as a `Vec`.
///
/// A list literal and a move from another candidate are spelled directly;
/// every other operation that mints a fresh list is rendered as for a shared
/// list and its elements taken (`Into::<Vec<_>>::into`), which is free for
/// the bare `Vec` most of them build and unwraps the uniquely held buffer of
/// the rest.
fn is_supported_definition(value: &Rvalue, candidates: &HashSet<LocalId>) -> bool {
    match value {
        Rvalue::Use(Operand::Move(Place::Local(source))) => candidates.contains(source),
        _ => smelt_mir::rvalue_mints_fresh_list(value),
    }
}

/// Whether every read of `local` sits in a position the emitter spells
/// against a `Vec`.
///
/// Counts total reads and supported reads through the same walk, so an
/// rvalue or terminator shape this module has not considered can only lower
/// the supported tally, never pass unnoticed.
fn every_read_is_supported(function: &MirFunction, local: LocalId) -> bool {
    let mut total = 0usize;
    let mut supported = 0usize;
    for block in &function.blocks {
        for statement in &block.statements {
            statement.reads(|read| match read {
                Read::Base(base) => total = total.saturating_add(usize::from(base == local)),
                Read::Operand(operand) => {
                    total = total.saturating_add(usize::from(operand.reads_local(local)));
                    supported =
                        supported.saturating_add(usize::from(is_element_read(operand, local)));
                }
            });
            supported = supported.saturating_add(supported_statement_reads(statement, local));
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| {
                total = total.saturating_add(usize::from(operand.reads_local(local)));
                supported = supported.saturating_add(usize::from(is_element_read(operand, local)));
            });
            if let Terminator::Return(operand) = terminator {
                supported = supported.saturating_add(usize::from(is_hand_off(operand, local)));
            }
        }
    }
    total == supported
}

/// How many operands of `statement` read the whole of `local` in a supported
/// position: a `push` or length receiver, or a hand-off. Element reads are
/// counted by the caller, wherever they sit.
fn supported_statement_reads(statement: &Statement, local: LocalId) -> usize {
    let value = match statement {
        Statement::Assign { value, .. }
        | Statement::AssignPlace {
            place: Place::Local(_),
            value,
        } => value,
        // An index or field write through the list, a write into a container
        // and a fused dict update are not spelled against a `Vec`.
        Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => return 0,
    };
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a whitelist: every rvalue not listed reads the local in an unsupported position"
    )]
    let (receivers, handed_off): (Vec<&Operand>, Vec<&Operand>) = match value {
        Rvalue::ListPush { list, item } => (vec![list], vec![item]),
        Rvalue::Len { operand } => (vec![operand], Vec::new()),
        Rvalue::Use(operand) => (Vec::new(), vec![operand]),
        Rvalue::List(items) | Rvalue::Tuple(items) => (Vec::new(), items.iter().collect()),
        Rvalue::Struct { fields, .. } => {
            (Vec::new(), fields.iter().map(|(_, field)| field).collect())
        }
        _ => (Vec::new(), Vec::new()),
    };
    let receiver_reads = receivers
        .into_iter()
        .filter(|operand| {
            matches!(
                operand,
                Operand::Copy(Place::Local(named)) | Operand::Move(Place::Local(named))
                    if *named == local
            )
        })
        .count();
    let hand_offs = handed_off
        .into_iter()
        .filter(|operand| is_hand_off(operand, local))
        .count();
    receiver_reads.saturating_add(hand_offs)
}

/// Whether `operand` moves `local` itself: a hand-off of its buffer.
fn is_hand_off(operand: &Operand, local: LocalId) -> bool {
    matches!(operand, Operand::Move(Place::Local(named)) if *named == local)
}

/// Whether `operand` reads one element of `local` (`xs[i]`) and nothing else
/// of it: an index that itself reads the list would need a second spelling.
///
/// Every operand read of a `Place::Index` renders through
/// `FunctionEmitter::place_expr`, whose list arms read the base through
/// [`super::list_read_expr`], so this is supported in any position.
fn is_element_read(operand: &Operand, local: LocalId) -> bool {
    match operand {
        Operand::Copy(Place::Index { base, index, .. })
        | Operand::Move(Place::Index { base, index, .. }) => {
            *base == local && !index.reads_local(local)
        }
        Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => false,
    }
}
