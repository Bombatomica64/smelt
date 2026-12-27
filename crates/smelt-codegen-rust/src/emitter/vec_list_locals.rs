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
//! A local is only worth a `Vec` when the frame works on it in place (one of
//! the native reads below) or moves it into another accepted local. One that
//! is only built and handed off would be built shared, unwrapped and wrapped
//! again, so it keeps `SmeltList<T>`.
//!
//! Reads:
//! * the receiver of `push` and of a length read (`Vec` has both), and the
//!   base of an element write `xs[i] = v` (grown with `resize`, written
//!   through `IndexMut`);
//! * the base of an element read `xs[i]`, in any position but a callee
//!   (rendered through [`super::list_read_expr`], which reads a `Vec` in place),
//!   and the receiver of one that may find nothing ([`Rvalue::OptionalIndex`]);
//! * a hand-off: the moved operand of a `return`, a tuple/list/struct
//!   literal element, a pushed item, a stored element, or a plain
//!   `let`/assignment. The
//!   operand renders `SmeltList::from(xs)`, or the bare `Vec` when the
//!   destination is itself an accepted local.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Type, TypeId};
use smelt_mir::{
    Callee, FuncId, LocalId, LocalInit, Mir, MirFunction, Operand, Place, Read, Rvalue, Statement,
    Terminator,
};

/// The list locals of `function` to emit as `Vec<T>`.
///
/// `owned` is the MIR verdict ([`super::EmitContext::frame_owned_lists`]);
/// the result is its subset whose every definition and read the emitter can
/// spell against a `Vec`.
///
/// In a Python program that can put a value of another type in a list
/// (`has_strays`), a list made of another one's items may hold it, which only
/// a `SmeltList` can.
pub(super) fn vec_list_locals(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<LocalId>,
    has_strays: bool,
) -> HashSet<LocalId> {
    let mut candidates: HashSet<LocalId> = owned
        .iter()
        .copied()
        .filter(|local| is_plain_list_local(mir, function, *local))
        .filter(|local| !(has_strays && may_hold_a_stray(function, *local)))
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
                let reads = read_tally(function, *local);
                // A local read only by hand-offs gains nothing from a `Vec`:
                // its value would be built as a shared list, unwrapped, and
                // wrapped again where it leaves.
                let worth_a_vec =
                    reads.native > 0 || moves_into_candidate(function, *local, &candidates);
                !every_definition_is_supported(function, *local, &candidates)
                    || !reads.is_spelled_as_vec()
                    || !worth_a_vec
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

/// [`vec_list_locals`] for every function of `mir`, from the same MIR verdict
/// the emitter reads; functions with none are left out.
pub(crate) fn by_function(mir: &Mir) -> HashMap<FuncId, HashSet<LocalId>> {
    let context_free = smelt_mir::analyze_list_escapes(mir);
    let has_strays = smelt_mir::wide_stores::stores_through_a_wider_name(mir);
    context_free
        .into_iter()
        .filter_map(|body| {
            let smelt_mir::BodyKey::Function(id) = body.key else {
                return None;
            };
            let function = mir.functions.get(usize::try_from(id.0).ok()?)?;
            let owned = body
                .locals
                .iter()
                .filter(|fact| fact.class.is_frame_owned())
                .map(|fact| fact.local)
                .collect::<HashSet<_>>();
            let lowered = vec_list_locals(mir, function, &owned, has_strays);
            (!lowered.is_empty()).then_some((id, lowered))
        })
        .collect()
}

/// Whether `local` is given the items of another list, or a list that a call
/// answers.
fn may_hold_a_stray(function: &MirFunction, local: LocalId) -> bool {
    function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            matches!(statement, Statement::Assign { dest, value } | Statement::AssignPlace { place: Place::Local(dest), value } if *dest == local && super::wide_operation::copies_items(value))
        }) || matches!(&block.terminator, Some(Terminator::Call { dest, .. }) if *dest == local)
    })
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

/// The declared type of `local`.
fn local_ty(function: &MirFunction, local: LocalId) -> Option<TypeId> {
    function
        .locals
        .get(usize::try_from(local.0).unwrap_or(usize::MAX))
        .map(|decl| decl.ty)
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
            if dest == local && !is_supported_definition(function, local, value, candidates) {
                return false;
            }
        }
        match &block.terminator {
            // A statically resolved call with no unwind edge binds its result
            // in one plain statement. The MIR verdict already says the callee
            // hands back a list nothing else holds (its summary's
            // `returns_fresh_list`), so the binding takes its elements.
            Some(Terminator::Call {
                callee: Callee::Static(_, _),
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
///
/// A move passes the `Vec` itself, so both locals must hold the same list
/// type; a move that converts the elements (`string[]` into `unknown[]`) is
/// not a bare move.
fn is_supported_definition(
    function: &MirFunction,
    local: LocalId,
    value: &Rvalue,
    candidates: &HashSet<LocalId>,
) -> bool {
    if let Rvalue::Use(Operand::Move(Place::Local(source))) = value {
        candidates.contains(source) && local_ty(function, *source) == local_ty(function, local)
    } else {
        smelt_mir::rvalue_mints_fresh_list(value)
    }
}

/// The reads of one local, sorted by how the emitter spells them.
#[derive(Debug, Clone, Copy, Default)]
struct ReadTally {
    /// Every read of the local.
    total: usize,
    /// Reads a `Vec` answers in place: an element read or write, a `push`, a
    /// length read.
    native: usize,
    /// Moves that hand the buffer out.
    hand_offs: usize,
}

impl ReadTally {
    /// Whether every read sits in a position the emitter spells against a
    /// `Vec`.
    const fn is_spelled_as_vec(self) -> bool {
        self.total == self.native.saturating_add(self.hand_offs)
    }

    /// Adds another tally of the same local.
    const fn add(self, other: Self) -> Self {
        Self {
            total: self.total.saturating_add(other.total),
            native: self.native.saturating_add(other.native),
            hand_offs: self.hand_offs.saturating_add(other.hand_offs),
        }
    }
}

/// The reads of `local`, sorted by how the emitter spells them.
///
/// Counts every read and the supported ones through the same walk, so an
/// rvalue or terminator shape this module has not considered can only lower
/// the supported tally, never pass unnoticed.
fn read_tally(function: &MirFunction, local: LocalId) -> ReadTally {
    let mut tally = ReadTally::default();
    let count_operand = |counts: &mut ReadTally, operand: &Operand| {
        counts.total = counts
            .total
            .saturating_add(usize::from(operand.reads_local(local)));
        counts.native = counts
            .native
            .saturating_add(usize::from(is_element_read(operand, local)));
    };
    // Calling an element (`handlers[0]()`) also passes the list as `this`, which
    // is the shared array: a second read, in no supported position.
    let count_receiver = |counts: &mut ReadTally, callee: Option<&Operand>| {
        let read = callee.is_some_and(|operand| is_element_read(operand, local));
        counts.total = counts.total.saturating_add(usize::from(read));
    };
    for block in &function.blocks {
        for statement in &block.statements {
            statement.reads(|read| match read {
                Read::Base(base) => {
                    tally.total = tally.total.saturating_add(usize::from(base == local));
                }
                Read::Operand(operand) => count_operand(&mut tally, operand),
            });
            tally = tally.add(supported_statement_reads(statement, local));
            if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                statement
            {
                count_receiver(&mut tally, called_value(value));
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| count_operand(&mut tally, operand));
            if let Terminator::Call { callee, .. } = terminator {
                let called = match callee {
                    Callee::Indirect(operand) => Some(operand),
                    Callee::Op(value, _) => called_value(value),
                    Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) => None,
                };
                count_receiver(&mut tally, called);
            }
            if let Terminator::Return(operand) = terminator {
                tally.hand_offs = tally
                    .hand_offs
                    .saturating_add(usize::from(is_hand_off(operand, local)));
            }
        }
    }
    tally
}

/// The function value `value` calls, for a call of one.
fn called_value(value: &Rvalue) -> Option<&Operand> {
    if let Rvalue::ClosureCall { callee, .. } | Rvalue::ClosureCallSpread { callee, .. } = value {
        Some(callee)
    } else {
        None
    }
}

/// Whether `local` is moved whole into another candidate (lowering's chain
/// of temporaries): the `Vec` then travels on, so the move is worth keeping
/// even when `local` itself is never read in place.
fn moves_into_candidate(
    function: &MirFunction,
    local: LocalId,
    candidates: &HashSet<LocalId>,
) -> bool {
    function
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .any(|statement| {
            matches!(
                statement,
                Statement::Assign {
                    dest,
                    value: Rvalue::Use(Operand::Move(Place::Local(source))),
                } | Statement::AssignPlace {
                    place: Place::Local(dest),
                    value: Rvalue::Use(Operand::Move(Place::Local(source))),
                } if *source == local && *dest != local && candidates.contains(dest)
            )
        })
}

/// The operands of `statement` that read the whole of `local` in a supported
/// position: a `push` or length receiver or an element write's base
/// (native), or a hand-off. Element reads are counted by the caller,
/// wherever they sit; `total` is left to the caller too.
fn supported_statement_reads(statement: &Statement, local: LocalId) -> ReadTally {
    let value = match statement {
        Statement::Assign { value, .. }
        | Statement::AssignPlace {
            place: Place::Local(_),
            value,
        } => value,
        // `xs[i] = v` grows and writes the `Vec` in place; the base is the
        // one read of `local` the place itself makes.
        Statement::AssignPlace {
            place: Place::Index { base, index, .. },
            value,
        } => {
            return ReadTally {
                total: 0,
                native: usize::from(*base == local && !index.reads_local(local)),
                hand_offs: value_hand_offs(value, local),
            };
        }
        // A field write through the list, a write into a global and a fused
        // dict update are not spelled against a `Vec`.
        Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => return ReadTally::default(),
    };
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a whitelist: every rvalue not listed reads the local in an unsupported position"
    )]
    let (receivers, handed_off): (Vec<&Operand>, Vec<&Operand>) = match value {
        Rvalue::ListPush { list, item } => (vec![list], vec![item]),
        Rvalue::Len { operand } | Rvalue::IsEmpty { operand, .. } => (vec![operand], Vec::new()),
        // `xs[i]` as an `Option`: `Vec::get` in place.
        Rvalue::OptionalIndex {
            receiver, index, ..
        } if !index.reads_local(local) => (vec![receiver], Vec::new()),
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
    ReadTally {
        total: 0,
        native: receiver_reads,
        hand_offs,
    }
}

/// How many operands of a value stored into another list's element move
/// `local`: `out[i] = cur` hands `cur` off.
fn value_hand_offs(value: &Rvalue, local: LocalId) -> usize {
    if let Rvalue::Use(operand) = value {
        usize::from(is_hand_off(operand, local))
    } else {
        0
    }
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
