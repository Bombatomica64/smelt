//! What a piece of a loop is made of, for the back end to write it.

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "what is not named here is refused, or does not concern the question"
)]

use std::collections::{BTreeMap, BTreeSet};

use smelt_hir::{BinOp, IntWidth, Language, Type, UnaryOp};

use super::folds::{Better, Fold, is_seen_elsewhere};
use super::shape::{Act, Counting, Region, Step};
use crate::flow_graph::liveness::Liveness;
use crate::{
    BlockId, BodyOwner, Callee, Constant, FuncId, LocalId, Mir, Operand, Place, Rvalue, Terminator,
};

/// How many turns a piece's loop has.
#[derive(Debug, Clone, PartialEq)]
pub enum Turns {
    /// As many as from the counter up to this, which is known once the head has run.
    Below(Operand),
    /// As many as a Python `range` has left.
    Range(LocalId),
}

/// The parts of a loop that counts up by one and is a function's own.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// The block that asks whether there is another turn.
    pub head: BlockId,
    /// Where a turn begins.
    pub turn: BlockId,
    /// Where the loop goes when it is done.
    pub after: BlockId,
    /// The number of the turn.
    pub counter: LocalId,
    /// How many turns there are.
    pub turns: Turns,
    /// What a turn reads from outside.
    pub reads: BTreeSet<LocalId>,
    /// What a turn has for itself.
    pub own: BTreeSet<LocalId>,
    /// The lists that have to have an element for each turn: Python throws where there is none.
    pub long: BTreeSet<LocalId>,
    /// The float sums with one term, under a condition, and whether the term is taken away.
    pub later: BTreeMap<LocalId, bool>,
    /// The functions that the turns give lists to, which get them as slices.
    pub on_slices: BTreeSet<FuncId>,
    /// How long a turn takes at most, in nanoseconds: each operation at the dearest that
    /// was measured of its kind, with the functions it calls. `u32::MAX` if nobody knows.
    pub nanoseconds: u32,
}

/// The number of the turn in the loop `region`, and its end if it goes up by one to it.
fn turns_of(
    mir: &Mir,
    region: &Region<'_>,
    counting: Counting,
    cond: &Operand,
) -> Option<(LocalId, Turns)> {
    let counter = match counting {
        Counting::Steps(counter) => counter,
        // Whether it goes up by one is asked when the loop is reached.
        Counting::Range(range) => {
            let counter = region.number_of(range)?;
            let mut asked = 0_usize;
            for step in &region.steps {
                step.read_locals(|local| {
                    asked = asked.saturating_add(usize::from(local == range));
                });
            }
            // The head and the next number.
            return (asked == 2).then_some((counter, Turns::Range(range)));
        }
    };
    let Rvalue::Binary {
        op: BinOp::Lt,
        lhs,
        rhs: end,
    } = region.only_write(cond.local()?)?.value()?
    else {
        return None;
    };
    let Rvalue::Binary {
        op: BinOp::Add,
        rhs: by,
        ..
    } = region.only_write(counter)?.value()?
    else {
        return None;
    };
    let is_one = match by {
        Operand::Const(Constant::Int(step)) => *step == 1,
        Operand::Const(Constant::Float(step)) => step.to_bits() == 1.0_f64.to_bits(),
        _ => false,
    };
    let counts = matches!(
        mir.types.get(region.body.local_decl(counter)?.ty),
        Some(Type::Float | Type::FixedInt(IntWidth::Usize | IntWidth::I64))
    );
    (lhs.local() == Some(counter) && is_one && counts).then(|| (counter, Turns::Below(end.clone())))
}

/// The piece of the loop `region`, if loops like it can be split already.
pub(super) fn of(
    mir: &Mir,
    region: &Region<'_>,
    counting: Counting,
    folds: &[Fold],
) -> Option<Piece> {
    let body = region.body;
    let head = body.blocks.get(region.natural.head)?;
    let Some(Terminator::Switch {
        cond,
        then_block,
        else_block,
    }) = &head.terminator
    else {
        return None;
    };
    let (counter, turns) = turns_of(mir, region, counting, cond)?;
    let ty = |local: LocalId| mir.types.get(body.local_decl(local)?.ty);
    let BodyOwner::Function(owner) = body.owner else {
        return None;
    };
    if !region.inner().is_empty() || region.leaves_early() {
        return None;
    }
    let is_python = mir.function(owner)?.language == Language::Python;
    let results: BTreeSet<LocalId> = folds
        .iter()
        .map(|fold| match fold {
            // Python's `max` of floats gives another answer in another order, where one is no number.
            Fold::Best(local, Better::Max | Better::Min)
                if is_python && ty(*local) == Some(&Type::Float) =>
            {
                None
            }
            Fold::Sum(local) | Fold::Store(local) | Fold::Flag(local, _) | Fold::Best(local, _) => {
                Some(*local)
            }
            Fold::Push(_) => None,
        })
        .collect::<Option<_>>()?;
    let own: BTreeSet<LocalId> = region
        .written()
        .into_iter()
        .filter(|local| *local != counter && !results.contains(local))
        .collect();
    // A `range` gives the number in the turn itself.
    let stepped = matches!(turns, Turns::Below(_)).then_some(counter);
    // A second counter goes from one turn to the next.
    let live = Liveness::of_terminators(body.blocks, body.locals.len());
    if own.iter().any(|local| live.at_entry(head.id, *local))
        || !is_left_out(region, &live, head.id, stepped)
    {
        return None;
    }
    let (mut reads, mut long) = (BTreeSet::new(), BTreeSet::new());
    for step in &region.steps {
        match step.act {
            Act::Value(_) | Act::Store(..) | Act::End(_) | Act::Call(Callee::Op(..), ..) => {}
            // What can throw has no piece yet, neither in the turn nor in what it calls.
            Act::Call(Callee::Static(id, _), ..) if mir.function(*id)?.can_throw => return None,
            Act::Call(Callee::Static(..), ..) => {}
            Act::Entry(_) | Act::Call(..) | Act::Wait => return None,
        }
        step.read_locals(|local| {
            let is_range = turns == Turns::Range(local);
            if !own.contains(&local) && !results.contains(&local) && local != counter && !is_range {
                reads.insert(local);
            }
        });
        if let Some(Rvalue::PythonListRead { list, .. }) = step.value() {
            long.extend(list.local());
        }
    }
    let is_number = |kind: &Type| {
        matches!(
            kind,
            Type::Bool | Type::Float | Type::FixedInt(_) | Type::Int | Type::PyInt
        )
    };
    let is_list = |local: LocalId| matches!(ty(local), Some(Type::List(item)) if mir.types.get(*item).is_some_and(is_number));
    let mut touched = reads.iter().chain(&own).chain(&results);
    let is_captured = touched.any(|local| is_seen_elsewhere(mir, region, *local));
    // The head is not in a piece.
    let in_turn = || {
        region
            .steps
            .iter()
            .filter(|step| step.block != head.id.index())
    };
    let is_read = |list: LocalId| {
        let mut is_read = false;
        in_turn()
            .filter(|step| !matches!(step.value(), Some(Rvalue::PyListStoreAt { .. })))
            .for_each(|step| step.read_locals(|local| is_read |= local == list));
        is_read
    };
    // A list that the turn itself takes from somewhere is not there before the loop.
    let fits = folds.iter().all(|fold| match fold {
        Fold::Store(local) => is_list(*local) && !is_read(*local) && !region.is_written(*local),
        Fold::Best(local, _) => ty(*local).is_some_and(is_number),
        Fold::Sum(_) | Fold::Flag(..) | Fold::Push(_) => true,
    }) && reads.iter().all(|local| {
        ty(*local).is_some_and(is_number)
            || (is_list(*local) && reads_as_slice(in_turn().copied(), *local))
    }) && own.iter().all(|local| ty(*local).is_some_and(is_number));
    let later = results.iter().filter_map(|sum| {
        let step = region
            .only_write(*sum)
            .filter(|_| ty(*sum) == Some(&Type::Float))?;
        let Rvalue::Binary { op, .. } = step.value()? else {
            return None;
        };
        (step.block != then_block.index()).then_some((*sum, *op == BinOp::Sub))
    });
    (fits && !is_captured).then(|| Piece {
        head: head.id,
        turn: *then_block,
        after: *else_block,
        counter,
        turns,
        reads,
        own,
        long,
        later: later.collect(),
        on_slices: BTreeSet::new(),
        nanoseconds: 0,
    })
}

/// Whether a piece may leave out the head and the step of the counter `stepped`, as it does: the step before
/// the loop runs the head once more, and a piece counts by itself. So the head only works out what
/// neither a turn nor the next head reads, and a turn reads its number as the head had it.
fn is_left_out(
    region: &Region<'_>,
    live: &Liveness,
    head: BlockId,
    stepped: Option<LocalId>,
) -> bool {
    region.steps.iter().enumerate().all(|(at, step)| {
        let in_head = step.block == head.index();
        match (step.dest, step.act) {
            (Some(dest), Act::Value(value)) if in_head => {
                value.mutated_receiver().is_none()
                    && !live.at_entry(head, dest)
                    && !region.reads_after(at, dest)
            }
            (_, Act::End(_)) => true,
            (Some(dest), _) if Some(dest) == stepped => !in_head && !region.reads_after(at, dest),
            _ => !in_head,
        }
    })
}

/// How long working out `value` takes at most.
pub(super) const fn cost(value: &Rvalue) -> u32 {
    match value {
        Rvalue::Binary { op: BinOp::Rem, .. } => 120,
        Rvalue::Use(_)
        | Rvalue::Binary { .. }
        | Rvalue::Unary {
            op: UnaryOp::Neg | UnaryOp::Not,
            ..
        }
        | Rvalue::PrimitiveCast { .. }
        | Rvalue::Len { .. } => 5,
        _ => 120,
    }
}

/// Whether `steps` use `list` only where a slice can stand: to read an element or the length,
/// or as the argument of a function.
pub(super) fn reads_as_slice<'mir>(
    steps: impl IntoIterator<Item = Step<'mir>>,
    list: LocalId,
) -> bool {
    steps.into_iter().all(|step| {
        let takes_list = matches!(step.act, Act::Call(Callee::Static(..), ..))
            || matches!(
                step.value(),
                Some(Rvalue::Len { .. } | Rvalue::PythonListRead { .. })
            );
        let mut fits =
            step.dest != Some(list) && !matches!(step.act, Act::Value(Rvalue::Closure { .. }));
        step.reads(|operand| {
            fits &= match operand.place() {
                Some(Place::Local(local)) => takes_list || *local != list,
                Some(Place::Field { base, .. }) => *base != list,
                _ => true,
            };
        });
        fits
    })
}
