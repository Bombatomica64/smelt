//! What a piece of a loop is made of, for the back end to write it.

use std::collections::{BTreeMap, BTreeSet};

use smelt_hir::{BinOp, IntWidth, Type, UnaryOp};

use super::folds::{Fold, is_seen_elsewhere};
use super::shape::{Act, Counting, Region};
use crate::{BlockId, BodyOwner, Constant, LocalId, Mir, Operand, Rvalue, Terminator};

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
    /// What it counts up to, known once the head has run.
    pub end: Operand,
    /// What a turn reads from outside.
    pub reads: BTreeSet<LocalId>,
    /// What a turn has for itself.
    pub own: BTreeSet<LocalId>,
    /// The float sums with one term, under a condition, and whether the term is taken away.
    pub later: BTreeMap<LocalId, bool>,
    /// How long a turn takes at most, in nanoseconds: each operation at the dearest that
    /// was measured of its kind.
    pub nanoseconds: u32,
}

/// The piece of the loop `region`, if loops like it can be split already.
pub(super) fn of(
    mir: &Mir,
    region: &Region<'_>,
    counting: Counting,
    folds: &[Fold],
) -> Option<Piece> {
    let body = region.body;
    let Counting::Steps(counter) = counting else {
        return None;
    };
    let head = body.blocks.get(region.natural.head)?;
    let Some(Terminator::Switch {
        cond,
        then_block,
        else_block,
    }) = &head.terminator
    else {
        return None;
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
        Operand::Const(Constant::Int(by)) => *by == 1,
        Operand::Const(Constant::Float(by)) => by.to_bits() == 1.0_f64.to_bits(),
        _ => false,
    };
    let ty = |local: LocalId| mir.types.get(body.local_decl(local)?.ty);
    let counts = matches!(
        ty(counter),
        Some(Type::Float | Type::FixedInt(IntWidth::Usize | IntWidth::I64))
    );
    if !matches!(body.owner, BodyOwner::Function(_))
        || lhs.local() != Some(counter)
        || !is_one
        || !counts
        || !region.inner().is_empty()
        || region.leaves_early()
    {
        return None;
    }
    let results: BTreeSet<LocalId> = folds
        .iter()
        .map(|fold| match fold {
            Fold::Sum(local) | Fold::Store(local) => Some(*local),
            Fold::Flag(..) | Fold::Best(..) | Fold::Push(_) => None,
        })
        .collect::<Option<_>>()?;
    let own: BTreeSet<LocalId> = region
        .written()
        .into_iter()
        .filter(|local| *local != counter && !results.contains(local))
        .collect();
    let mut reads = BTreeSet::new();
    let mut nanoseconds = 0_u32;
    for step in &region.steps {
        match step.act {
            Act::Value(value) | Act::Store(_, value) => {
                nanoseconds = nanoseconds.saturating_add(cost(value));
            }
            Act::End(_) => {}
            Act::Entry(_) | Act::Call(..) | Act::Wait => return None,
        }
        step.read_locals(|local| {
            if !own.contains(&local) && !results.contains(&local) && local != counter {
                reads.insert(local);
            }
        });
    }
    let is_number = |ty: &Type| matches!(ty, Type::Bool | Type::Float | Type::FixedInt(_));
    let is_list = |local: LocalId| matches!(ty(local), Some(Type::List(item)) if mir.types.get(*item).is_some_and(is_number));
    let mut touched = reads.iter().chain(&own).chain(&results);
    let is_captured = touched.any(|local| is_seen_elsewhere(mir, region, *local));
    let fits = folds.iter().all(|fold| match fold {
        Fold::Store(local) => is_list(*local),
        _ => true,
    }) && reads
        .iter()
        .all(|local| is_list(*local) || ty(*local).is_some_and(is_number))
        && own.iter().all(|local| ty(*local).is_some_and(is_number));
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
        end: end.clone(),
        reads,
        own,
        later: later.collect(),
        nanoseconds,
    })
}

/// How long working out `value` takes at most.
const fn cost(value: &Rvalue) -> u32 {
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
