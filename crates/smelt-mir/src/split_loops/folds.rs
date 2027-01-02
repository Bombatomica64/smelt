//! What the turns of a loop add up, and whether that can be cut and joined.
//!
//! A variable that goes from one turn to the next ties the turns together, unless each turn
//! only adds to it in a way that does not ask where the count began: `n++`, a largest value,
//! a flag, an element at the end of a list. Each of those is a [`Fold`].

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "what is not named here is refused, or does not concern the question"
)]

use std::collections::{BTreeSet, HashSet};

use smelt_hir::{BinOp, NumericExtremaOp, PrimitiveCastOp, Span, Type};

use super::shape::{Act, Counting, Region, Step, steps};
use super::turn::{Plain, Reading, Scope};
use super::{Kept, Stop, Why};
use crate::flow_graph::liveness::Liveness;
use crate::int_bools::place_ty;
use crate::{Constant, LocalId, Mir, Operand, Place, Rvalue, Terminator};

/// Which value a variable keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Better {
    /// The larger, as `Math.max` has it: not a number wins, and 0 is above -0.
    Max,
    /// The smaller, as `Math.min` has it.
    Min,
    /// The first of the largest: `if (x > best) best = x`.
    FirstLargest,
    /// The last of the largest: `if (x >= best) best = x`.
    LastLargest,
    /// The first of the smallest.
    FirstSmallest,
    /// The last of the smallest.
    LastSmallest,
}

/// A variable that the turns add to, and how.
#[derive(Debug, Clone, PartialEq)]
pub enum Fold {
    /// A sum of whole numbers.
    Sum(LocalId),
    /// It gets this constant or stays as it was.
    Flag(LocalId, Constant),
    /// It keeps the best value.
    Best(LocalId, Better),
    /// A list that gets new elements at its end.
    Push(LocalId),
    /// A list or a typed array whose element at the number of the turn is written.
    Store(LocalId),
}

/// What one step does to a variable, if it is a fold.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// Adds a term, which is whole or not.
    Adds(bool),
    /// Sets a constant.
    Sets(Constant),
    /// Takes the better of two.
    Keeps(Better),
}

/// Whether what each turn gives can leave its thread.
pub(super) fn results(reading: &Reading<'_, '_>, scope: &Scope<'_>) -> Result<(), Stop> {
    for step in &scope.steps {
        let given = match step.act {
            Act::Value(Rvalue::ListPush { list, item }) => {
                let is_result = list.local().is_some_and(|own| scope.is_outside(own));
                is_result.then_some(item)
            }
            Act::Store(Place::Index { base, .. }, Rvalue::Use(item)) => {
                scope.is_outside(*base).then_some(item)
            }
            Act::End(Terminator::Return(item)) => Some(item),
            _ => None,
        };
        if let Some(item) = given {
            gives(reading, scope, item).map_err(|why| scope.stop(why, step.at))?;
        }
    }
    Ok(())
}

/// Whether `item` can leave its thread.
fn gives(reading: &Reading<'_, '_>, scope: &Scope<'_>, item: &Operand) -> Result<(), Why> {
    const OTHER: &str = "an object that holds more than numbers and booleans";
    let (Operand::Copy(place) | Operand::Move(place)) = item else {
        return match item {
            Operand::Const(Constant::String(_) | Constant::StringUnits(_)) => {
                Err(Why::Gives("text"))
            }
            _ => Ok(()),
        };
    };
    let Some(ty) = place_ty(reading.mir, scope.body, place) else {
        return Ok(());
    };
    let kept = match reading.plain(ty) {
        Plain::Value => return Ok(()),
        Plain::List | Plain::Bytes => return Err(Why::Gives("a list")),
        Plain::Range => return Err(Why::Gives(OTHER)),
        Plain::No(kept, _) => kept,
    };
    match reading.mir.types.get(ty) {
        Some(Type::List(_)) => return Err(Why::Gives("a list")),
        Some(Type::Function(_)) => return Err(Why::Gives("a function")),
        Some(Type::String | Type::PyStr) => return Err(Why::Gives("text")),
        _ => {}
    }
    if kept != Kept::Object && kept != Kept::Text {
        // Reading the turn tells what has no type, or finds that it is always a number.
        return Ok(());
    }
    let is_plain = |operand: &Operand| match operand {
        Operand::Copy(part) | Operand::Move(part) => place_ty(reading.mir, scope.body, part)
            .is_none_or(|own| reading.plain(own) == Plain::Value),
        Operand::Const(constant) => {
            !matches!(constant, Constant::String(_) | Constant::StringUnits(_))
        }
    };
    let holds_plain = match item.local().and_then(|local| scope.value_of(local)) {
        Some(Rvalue::Struct { fields, .. }) => fields.iter().all(|(_, field)| is_plain(field)),
        Some(Rvalue::Dict(entries)) => entries.iter().all(|(_, value)| is_plain(value)),
        // An object that was there before the turn. Reading the turn says so.
        _ => return Ok(()),
    };
    Err(if holds_plain {
        Why::NewObject
    } else {
        Why::Gives(OTHER)
    })
}

/// The folds of the loop `region`, or the variable that is none.
pub(super) fn of_loop(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    region: &Region<'_>,
    counting: Counting,
) -> Result<Vec<Fold>, Stop> {
    let mut found = Vec::new();
    let body = region.body;
    let live = Liveness::of_terminators(body.blocks, body.locals.len());
    let Some(head) = body.blocks.get(region.natural.head).map(|block| block.id) else {
        return Ok(found);
    };
    for local in region.written() {
        // What goes up by a constant in every turn is known at each of them.
        if !live.at_entry(head, local) || region.step_of(local).is_some() {
            continue;
        }
        let Some(at) = region.writes(local).next().map(|step| step.at) else {
            continue;
        };
        let name = || reading.subject(body, local);
        if is_seen_elsewhere(reading.mir, region, local) {
            return Err(scope.stop(Why::WritesShared(name()), at));
        }
        let changes: Vec<Option<Change>> = region
            .writes(local)
            .map(|step| change(reading, scope, region, local, step))
            .collect();
        let reads = count_reads(&region.steps, local);
        found.push(fold(local, &changes, reads, name).map_err(|why| scope.stop(why, at))?);
    }
    found.extend(pushes(reading, scope, region)?);
    found.extend(stores(reading, scope, region, counting)?);
    Ok(found)
}

/// The fold of a `reduce`: what its closure does to its first parameter.
pub(super) fn of_method(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    value: &Rvalue,
) -> Result<Vec<Fold>, Stop> {
    let Rvalue::ListReduce { .. } = value else {
        return Ok(Vec::new());
    };
    let Some(local) = scope.body.params.first().copied() else {
        return Ok(Vec::new());
    };
    let mut changes = Vec::new();
    let mut first = None;
    for step in &scope.steps {
        let Act::End(Terminator::Return(given)) = step.act else {
            continue;
        };
        first.get_or_insert(step.at);
        let given_value = given.local().and_then(|own| scope.value_of(own));
        changes.push(given_value.and_then(|made| added(reading, scope, local, made)));
    }
    let Some(at) = first else {
        return Ok(Vec::new());
    };
    let name = || reading.subject(scope.body, local);
    let reads = count_reads(&scope.steps, local);
    let found = fold(local, &changes, reads, name).map_err(|why| scope.stop(why, at))?;
    Ok(vec![found])
}

/// The one fold that `changes`, all that is done to `local`, make up. `reads` is how often
/// it is read, and each change but a constant reads it once.
fn fold(
    local: LocalId,
    changes: &[Option<Change>],
    reads: usize,
    name: impl Fn() -> String,
) -> Result<Fold, Why> {
    let known: Vec<&Change> = changes.iter().flatten().collect();
    let Some(first) = known.first() else {
        return Err(Why::Carried(name()));
    };
    let is_same = |change: &&Change| match (first, change) {
        (Change::Adds(_), Change::Adds(_)) => true,
        (one, other) => one == other,
    };
    if known.len() != changes.len() || !known.iter().all(is_same) {
        return Err(Why::SeveralFolds(name()));
    }
    let own_reads = match first {
        Change::Sets(_) => 0,
        Change::Adds(_) | Change::Keeps(_) => known.len(),
    };
    if reads != own_reads {
        return Err(Why::ReadsFold(name()));
    }
    match first {
        Change::Adds(_) if known.contains(&&Change::Adds(false)) => Err(Why::Inexact(name())),
        Change::Adds(_) => Ok(Fold::Sum(local)),
        Change::Sets(constant) => Ok(Fold::Flag(local, constant.clone())),
        Change::Keeps(better) => Ok(Fold::Best(local, *better)),
    }
}

/// How often `steps` read `local`.
fn count_reads(steps: &[Step<'_>], local: LocalId) -> usize {
    let mut count = 0_usize;
    for step in steps {
        step.read_locals(|read| count = count.saturating_add(usize::from(read == local)));
    }
    count
}

/// Whether a closure, this one or one made here, has `local` too.
pub(super) fn is_seen_elsewhere(mir: &Mir, region: &Region<'_>, local: LocalId) -> bool {
    let body = region.body;
    let is_captured = |step: Step<'_>| match step.act {
        Act::Value(Rvalue::Closure { id, .. }) => mir
            .closure(*id)
            .is_some_and(|made| made.captures.iter().any(|own| own.source_local == local)),
        _ => false,
    };
    body.captures
        .iter()
        .any(|capture| capture.target_local == Some(local))
        || (0..body.blocks.len())
            .flat_map(|block| steps(body, block))
            .any(is_captured)
}

/// What `step`, which writes `local`, does to it.
fn change(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    region: &Region<'_>,
    local: LocalId,
    step: &Step<'_>,
) -> Option<Change> {
    match step.value()? {
        Rvalue::Use(Operand::Const(constant)) => Some(Change::Sets(constant.clone())),
        Rvalue::Use(taken) => compared(region, local, step.block, taken).map(Change::Keeps),
        made => added(reading, scope, local, made),
    }
}

/// What `local` becomes when it gets `made`.
fn added(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    local: LocalId,
    made: &Rvalue,
) -> Option<Change> {
    let is_it = |operand: &Operand| operand.local() == Some(local);
    match made {
        Rvalue::Binary { op, lhs, rhs } => {
            let term = match op {
                BinOp::Add | BinOp::Sub if is_it(lhs) => rhs,
                BinOp::Add if is_it(rhs) => lhs,
                _ => return None,
            };
            let is_whole = is_whole(reading, scope, term, &mut HashSet::new());
            (!term.reads_local(local)).then_some(Change::Adds(is_whole))
        }
        Rvalue::NumericExtrema {
            op,
            args,
            spread: None,
        } => {
            let better = match op {
                NumericExtremaOp::Max => Better::Max,
                NumericExtremaOp::Min => Better::Min,
            };
            let own = args.iter().filter(|arg| is_it(arg)).count();
            (own == 1).then_some(Change::Keeps(better))
        }
        _ => None,
    }
}

/// Which value `local` keeps where `block` gives it `taken`, and the block is only reached
/// if `taken` compares as better. Nothing else may hang on that comparison: how often a turn
/// finds a better value depends on the turns before.
fn compared(region: &Region<'_>, local: LocalId, block: usize, taken: &Operand) -> Option<Better> {
    let mut entering = region.steps.iter().filter(|step| {
        matches!(step.act, Act::End(end) if end.successors().iter().any(|next| next.index() == block))
    });
    let Act::End(Terminator::Switch {
        cond,
        then_block,
        else_block,
    }) = entering.next()?.act
    else {
        return None;
    };
    let only_keeps = region
        .steps
        .iter()
        .filter(|step| step.block == block)
        .all(|step| match step.act {
            Act::End(Terminator::Goto(next)) => next == else_block,
            _ => step.dest == Some(local),
        });
    if entering.next().is_some()
        || then_block.index() != block
        || !only_keeps
        || count_reads(&region.steps, cond.local()?) != 1
    {
        return None;
    }
    let Some(Rvalue::Binary { op, lhs, rhs }) = region.only_write(cond.local()?)?.value() else {
        return None;
    };
    let is_taken = |operand: &Operand| match (operand.place(), taken.place()) {
        (Some(Place::Local(one)), Some(Place::Local(other))) => {
            one == other && (region.only_write(*one).is_some() || !region.is_written(*one))
        }
        // No turn writes what it reads, so the same place still has the same value.
        (Some(one), Some(other)) => one == other,
        _ => false,
    };
    let is_it = |operand: &Operand| operand.local() == Some(local);
    let compares = if is_taken(lhs) && is_it(rhs) {
        *op
    } else if is_it(lhs) && is_taken(rhs) {
        match op {
            BinOp::Lt => BinOp::Gt,
            BinOp::Lte => BinOp::Gte,
            BinOp::Gt => BinOp::Lt,
            BinOp::Gte => BinOp::Lte,
            _ => return None,
        }
    } else {
        return None;
    };
    match compares {
        BinOp::Gt => Some(Better::FirstLargest),
        BinOp::Gte => Some(Better::LastLargest),
        BinOp::Lt => Some(Better::FirstSmallest),
        BinOp::Lte => Some(Better::LastSmallest),
        _ => None,
    }
}

/// Whether `operand` is a whole number, or none at all: infinite or not a number, which the
/// program finds when it adds up how large the terms are. Of the locals in `open` that is
/// being asked.
fn is_whole(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    operand: &Operand,
    open: &mut HashSet<LocalId>,
) -> bool {
    let place = match operand {
        Operand::Const(Constant::Float(value)) => return value.fract() == 0.0_f64,
        Operand::Const(Constant::Int(_) | Constant::PyInt(_) | Constant::Bool(_)) => return true,
        Operand::Const(_) => return false,
        Operand::Copy(place) | Operand::Move(place) => place,
    };
    let holds = |ty: Option<smelt_hir::TypeId>| ty.and_then(|own| reading.mir.types.get(own));
    if let Some(Type::Bool | Type::Int | Type::PyInt | Type::FixedInt(_)) =
        holds(place_ty(reading.mir, scope.body, place))
    {
        return true;
    }
    match place {
        Place::Local(local) => {
            if !open.insert(*local) {
                return true;
            }
            let mut writes = scope.writes(*local).peekable();
            writes.peek().is_some()
                && writes.all(|step| {
                    step.value()
                        .is_some_and(|value| is_whole_value(reading, scope, value, open))
                })
        }
        // The elements of a typed array of integers.
        Place::Index { base, .. } => {
            let Some(Type::Class { name, .. }) =
                holds(scope.body.local_decl(*base).map(|decl| decl.ty))
            else {
                return false;
            };
            let class = reading.mir.symbols.get(*name).unwrap_or_default();
            smelt_stdlib::is_typed_array_class_name(class) && !class.starts_with("Float")
        }
        Place::Field { .. } | Place::Global { .. } => false,
    }
}

/// Whether `value` gives a whole number, or none at all ([`is_whole`]).
fn is_whole_value(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    value: &Rvalue,
    open: &mut HashSet<LocalId>,
) -> bool {
    let mut is_whole = |operand: &Operand| is_whole(reading, scope, operand, open);
    match value {
        Rvalue::Use(operand)
        | Rvalue::NumericAbs { operand }
        | Rvalue::PrimitiveCast {
            op: PrimitiveCastOp::ToFloat,
            operand,
        } => is_whole(operand),
        Rvalue::Binary { op, lhs, rhs } => match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Rem => is_whole(lhs) && is_whole(rhs),
            BinOp::Shl
            | BinOp::Shr
            | BinOp::UShr
            | BinOp::BitAnd
            | BinOp::BitOr
            | BinOp::BitXor
            | BinOp::IMul => true,
            _ => false,
        },
        Rvalue::NumericExtrema {
            args, spread: None, ..
        } => args.iter().all(is_whole),
        Rvalue::NumericRound { .. }
        | Rvalue::Len { .. }
        | Rvalue::ByteArrayOp { .. }
        | Rvalue::PrimitiveCast {
            op: PrimitiveCastOp::ToInt | PrimitiveCastOp::ToInt32,
            ..
        } => true,
        _ => false,
    }
}

/// The lists that the turns add elements to.
fn pushes(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    region: &Region<'_>,
) -> Result<Vec<Fold>, Stop> {
    let mut lists: Vec<(LocalId, Span)> = Vec::new();
    for step in &region.steps {
        if let Some(Rvalue::ListPush { list: to, .. }) = step.value()
            && let Some(list) = to.local().filter(|own| scope.is_outside(*own))
            && !lists.iter().any(|(known, _)| *known == list)
        {
            lists.push((list, step.at));
        }
    }
    for (list, at) in &lists {
        let name = || reading.subject(region.body, *list);
        if !is_only_name(region, *list, is_seen_elsewhere(reading.mir, region, *list)) {
            return Err(scope.stop(Why::Aliased(name()), *at));
        }
        let adds = |step: &&Step<'_>| matches!(step.value(), Some(Rvalue::ListPush { list: to, .. }) if to.local() == Some(*list));
        let gives_length = |step: &Step<'_>| {
            step.dest
                .is_some_and(|length| count_reads(&region.steps, length) > 0)
        };
        let adding: Vec<&Step<'_>> = region.steps.iter().filter(adds).collect();
        let is_read = count_reads(&region.steps, *list) != adding.len()
            || adding.iter().any(|step| gives_length(step))
            || region.steps.iter().any(
                |step| matches!(step.act, Act::Store(Place::Index { base, .. }, _) if base == list),
            );
        if is_read {
            return Err(scope.stop(Why::ReadsFold(name()), *at));
        }
    }
    Ok(lists
        .into_iter()
        .map(|(list, _)| Fold::Push(list))
        .collect())
}

/// Whether `list` was made in this body and nothing else holds it when the loop runs.
fn is_only_name(region: &Region<'_>, list: LocalId, is_captured: bool) -> bool {
    let body = region.body;
    if is_captured || body.params.contains(&list) {
        return false;
    }
    let all = || (0..body.blocks.len()).flat_map(|block| steps(body, block));
    let is_new = |value: &Rvalue| {
        matches!(
            value,
            Rvalue::List(_) | Rvalue::ListFromLength { .. } | Rvalue::ListWithCapacity { .. }
        )
    };
    let made_new = |local: LocalId| {
        let mut writes = all().filter(|step| step.dest == Some(local)).peekable();
        writes.peek().is_some() && writes.all(|step| step.value().is_some_and(is_new))
    };
    let mut writes = all().filter(|step| step.dest == Some(list)).peekable();
    let is_made = writes.peek().is_some()
        && writes.all(|step| match step.value() {
            Some(Rvalue::Use(Operand::Move(Place::Local(from)))) => made_new(*from),
            Some(value) => is_new(value),
            None => false,
        });
    let before: BTreeSet<usize> = region.before(list);
    is_made
        && before.iter().all(|block| {
            let own = steps(body, *block);
            // In the block that makes it, what stands above is of an earlier list.
            let from = own
                .iter()
                .rposition(|step| step.dest == Some(list))
                .unwrap_or(0);
            own.iter().skip(from).all(|step| names_no_more(step, list))
        })
}

/// Whether `step` gives `list` no other name: it does not read it, or asks or changes only
/// what is in it.
fn names_no_more(step: &Step<'_>, list: LocalId) -> bool {
    let is_it = |operand: &Operand| operand.local() == Some(list);
    let mut reads = 0_usize;
    step.reads(|operand| reads = reads.saturating_add(usize::from(is_it(operand))));
    let as_receiver = match step.value() {
        Some(
            Rvalue::Len { operand }
            | Rvalue::IsEmpty { operand, .. }
            | Rvalue::ListPush { list: operand, .. }
            | Rvalue::ListPop { list: operand, .. }
            | Rvalue::ListClear { list: operand },
        ) => usize::from(is_it(operand)),
        _ => 0,
    };
    reads == as_receiver
}

/// What holds the list that a turn reaches through a local.
#[derive(Debug, PartialEq)]
enum Storage {
    /// The local itself, or the property it was taken from.
    Place(Place),
    /// A variable of the module.
    Module(u32),
}

/// The storage that a turn reaches through `local`.
fn storage(scope: &Scope<'_>, local: LocalId) -> Storage {
    match scope.value_of(local) {
        Some(Rvalue::Use(Operand::Copy(from) | Operand::Move(from))) => match from {
            Place::Local(other) if *other != local => storage(scope, *other),
            _ => Storage::Place(from.clone()),
        },
        Some(Rvalue::GlobalGet { global }) => Storage::Module(*global),
        _ => Storage::Place(Place::Local(local)),
    }
}

/// The lists and typed arrays that the turns write at their own number.
fn stores(
    reading: &Reading<'_, '_>,
    scope: &Scope<'_>,
    region: &Region<'_>,
    counting: Counting,
) -> Result<Vec<Fold>, Stop> {
    let mut lists: Vec<LocalId> = Vec::new();
    for step in &region.steps {
        let Act::Store(Place::Index { base, index, .. }, _) = step.act else {
            continue;
        };
        if !scope.is_outside(*base) {
            continue;
        }
        let name = || reading.subject(region.body, *base);
        let is_at_turn = match counting {
            Counting::Steps(counter) => region.is_counter(index, counter),
            Counting::Range(_) => scope.is_number(index),
        };
        if !is_at_turn {
            return Err(scope.stop(Why::WritesShared(name()), step.at));
        }
        let own = storage(scope, *base);
        for other in &region.steps {
            let mut is_read = false;
            other.reads(|operand| {
                is_read |= match operand.place() {
                    Some(Place::Index { base: read, .. }) => storage(scope, *read) == own,
                    Some(Place::Local(local)) => {
                        let names_it = matches!(
                            other.value(),
                            Some(
                                Rvalue::Use(_) | Rvalue::Len { .. } | Rvalue::PyListStoreAt { .. }
                            )
                        );
                        storage(scope, *local) == own && !names_it
                    }
                    _ => false,
                };
            });
            if is_read {
                return Err(scope.stop(Why::ReadsWritten(name()), other.at));
            }
        }
        if !lists.contains(base) {
            lists.push(*base);
        }
    }
    Ok(lists.into_iter().map(Fold::Store).collect())
}
