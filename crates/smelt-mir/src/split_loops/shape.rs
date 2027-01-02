//! The form of a loop: its blocks, what they do, and how it counts to its end.

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "what is not named here is refused, or does not concern the question"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::{BinOp, PrimitiveCastOp, PyCollectionMethod, Span, Type};

use crate::flow_graph::FlowGraph;
use crate::{
    Callee, Constant, ExceptionHandler, LocalId, LocalKind, Mir, MirBody, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// One loop of a body, by the positions of its blocks.
#[derive(Debug, Clone)]
pub(super) struct Natural {
    /// The block that every turn begins with.
    pub(super) head: usize,
    /// Its blocks.
    pub(super) blocks: BTreeSet<usize>,
}

/// The loops of `body`. Two that begin with the same block are one.
pub(super) fn naturals(body: MirBody<'_>) -> Vec<Natural> {
    let graph = FlowGraph::of_terminators(body.blocks, body.entry.index());
    let predecessors = graph.predecessors();
    let dominators = graph.dominators();
    (0..body.blocks.len())
        .filter_map(|head| {
            let before = predecessors.get(head).into_iter().flatten().copied();
            let latches: Vec<usize> = before
                .filter(|block| dominators.reached(*block) && dominators.dominates(head, *block))
                .collect();
            let inner = latches.iter().flat_map(|latch| {
                let mut blocks = if *latch == head {
                    HashSet::new()
                } else {
                    FlowGraph::between(&predecessors, head, *latch)
                };
                blocks.insert(*latch);
                blocks
            });
            let blocks = inner.chain([head]).collect();
            (!latches.is_empty()).then_some(Natural { head, blocks })
        })
        .collect()
}

/// What one step of a block does.
#[derive(Debug, Clone, Copy)]
pub(super) enum Act<'mir> {
    /// Works out a value.
    Value(&'mir Rvalue),
    /// Writes a place.
    Store(&'mir Place, &'mir Rvalue),
    /// Updates an entry of a dictionary.
    Entry(LocalId),
    /// Calls.
    Call(&'mir Callee, &'mir [Operand], Option<ExceptionHandler>),
    /// Waits for a future.
    Wait,
    /// Goes on somewhere, or leaves the body.
    End(&'mir Terminator),
}

/// A step of a block.
#[derive(Debug, Clone, Copy)]
pub(super) struct Step<'mir> {
    /// The position of its block.
    pub(super) block: usize,
    /// The local that gets the result.
    pub(super) dest: Option<LocalId>,
    /// What it does.
    pub(super) act: Act<'mir>,
    /// Where it is in the source, as near as is known.
    pub(super) at: Span,
}

impl<'mir> Step<'mir> {
    /// The value it works out, also by an operation that can throw.
    pub(super) fn value(&self) -> Option<&'mir Rvalue> {
        match self.act {
            Act::Value(value) | Act::Store(_, value) => Some(value),
            Act::Call(Callee::Op(value, _), ..) => Some(value),
            Act::Call(..) | Act::Entry(_) | Act::Wait | Act::End(_) => None,
        }
    }

    /// Each operand it reads, the index of a place it writes included.
    pub(super) fn reads(&self, mut visit: impl FnMut(&'mir Operand)) {
        match self.act {
            Act::Value(value) => value.reads(visit),
            Act::Store(place, value) => {
                if let Place::Index { index, .. } = place {
                    visit(index);
                }
                value.reads(visit);
            }
            Act::Call(callee, args, _) => {
                match callee {
                    Callee::Op(value, _) => value.reads(&mut visit),
                    Callee::Indirect(called) => visit(called),
                    Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
                }
                args.iter().for_each(visit);
            }
            Act::End(end) => end.reads(visit),
            Act::Entry(_) | Act::Wait => {}
        }
    }

    /// Each local it reads, other than as the container it writes to.
    pub(super) fn read_locals(&self, mut visit: impl FnMut(LocalId)) {
        self.reads(|operand| operand.read_locals(&mut visit));
    }
}

/// What the block at `block` does, in order.
pub(super) fn steps(body: MirBody<'_>, block: usize) -> Vec<Step<'_>> {
    let Some(own) = body.blocks.get(block) else {
        return Vec::new();
    };
    let step = |dest: Option<LocalId>, act| {
        let temp = dest
            .and_then(|local| body.local_decl(local))
            .filter(|decl| decl.kind == LocalKind::Temp);
        Step {
            block,
            dest,
            act,
            at: temp.map_or(own.span, |decl| decl.span),
        }
    };
    let statements = own
        .statements
        .iter()
        .filter_map(|statement| match statement {
            Statement::Assign { dest, value } => Some(step(Some(*dest), Act::Value(value))),
            Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => Some(step(Some(*dest), Act::Value(value))),
            Statement::AssignPlace { place, value } => Some(step(None, Act::Store(place, value))),
            Statement::DictEntryUpdate { base, current, .. } => {
                Some(step(Some(*current), Act::Entry(*base)))
            }
            Statement::StorageLive(_) => None,
        });
    let end = own.terminator.as_ref().map(|end| match end {
        Terminator::Call {
            callee,
            args,
            dest,
            unwind,
            ..
        } => step(Some(*dest), Act::Call(callee, args, *unwind)),
        Terminator::Await { dest, .. } => step(Some(*dest), Act::Wait),
        Terminator::Goto(_)
        | Terminator::Switch { .. }
        | Terminator::Match { .. }
        | Terminator::Return(_)
        | Terminator::Throw(_) => step(None, Act::End(end)),
    });
    statements.chain(end).collect()
}

/// How a loop comes to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counting {
    /// A variable goes up or down by a constant in every turn, to an end.
    Steps(LocalId),
    /// A Python `range` gives the next number.
    Range(LocalId),
}

/// Why a loop does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Endless {
    /// It counts nothing.
    NoEnd,
    /// It asks an iterator for more.
    NotAList,
    /// A turn changes this variable.
    Changes(LocalId),
}

/// A loop with what its blocks do.
#[derive(Debug)]
pub(super) struct Region<'mir> {
    /// The body it is in.
    pub(super) body: MirBody<'mir>,
    /// Its blocks.
    pub(super) natural: Natural,
    /// What they do, in the order of the blocks.
    pub(super) steps: Vec<Step<'mir>>,
    /// The steps that write each local, by their position.
    writes: HashMap<LocalId, Vec<usize>>,
}

impl<'mir> Region<'mir> {
    /// The loop `natural` of `body`.
    pub(super) fn of(body: MirBody<'mir>, natural: Natural) -> Self {
        let steps: Vec<Step<'mir>> = natural
            .blocks
            .iter()
            .flat_map(|block| steps(body, *block))
            .collect();
        let mut writes: HashMap<LocalId, Vec<usize>> = HashMap::new();
        for (position, step) in steps.iter().enumerate() {
            if let Some(dest) = step.dest {
                writes.entry(dest).or_default().push(position);
            }
        }
        Self {
            body,
            natural,
            steps,
            writes,
        }
    }

    /// The steps that write `local`.
    pub(super) fn writes(&self, local: LocalId) -> impl Iterator<Item = &Step<'mir>> {
        let own = self.writes.get(&local).into_iter().flatten();
        own.filter_map(|position| self.steps.get(*position))
    }

    /// Whether a step writes `local` itself.
    pub(super) fn is_written(&self, local: LocalId) -> bool {
        self.writes.contains_key(&local)
    }

    /// Where a turn changes `local`, or what it holds.
    pub(super) fn change_of(&self, local: LocalId) -> Option<Span> {
        let changes = |step: &&Step<'_>| {
            step.dest == Some(local)
                || step
                    .value()
                    .and_then(Rvalue::mutated_receiver)
                    .and_then(Operand::local)
                    == Some(local)
                || matches!(step.act, Act::Store(Place::Index { base, .. }, _) if *base == local)
        };
        self.steps.iter().rev().find(changes).map(|step| step.at)
    }

    /// The one step that writes `local`.
    pub(super) fn only_write(&self, local: LocalId) -> Option<&Step<'mir>> {
        let mut own = self.writes(local);
        own.next().filter(|_| own.next().is_none())
    }

    /// The locals that are written, in the order of the first write.
    pub(super) fn written(&self) -> Vec<LocalId> {
        let mut seen = HashSet::new();
        let dests = self.steps.iter().filter_map(|step| step.dest);
        dests.filter(|dest| seen.insert(*dest)).collect()
    }

    /// Whether a step that leaves the loop is another than the head. What a call does when it
    /// throws is no such step: whether it can is asked of the function.
    pub(super) fn leaves_early(&self) -> bool {
        self.natural.blocks.iter().any(|block| {
            let here = self.body.blocks.get(*block);
            *block != self.natural.head
                && here
                    .and_then(|own| own.terminator.as_ref())
                    .is_none_or(|end| {
                        let next = match end {
                            Terminator::Call { target, .. } => vec![*target],
                            other => other.successors(),
                        };
                        next.iter()
                            .any(|to| !self.natural.blocks.contains(&to.index()))
                    })
        })
    }

    /// Whether `local` goes up or down by a constant, once in every turn: then its value at
    /// each turn follows from the first. The answer is whether it goes up.
    pub(super) fn step_of(&self, local: LocalId) -> Option<bool> {
        let write = self.only_write(local)?;
        let Act::Value(Rvalue::Binary { op, lhs, rhs }) = write.act else {
            return None;
        };
        if lhs.local() != Some(local) || !self.runs_each_turn(write.block) {
            return None;
        }
        let by = match rhs {
            Operand::Const(Constant::Int(by)) => by.signum(),
            Operand::Const(Constant::Float(by)) if by.fract() == 0.0_f64 && by.is_finite() => {
                i64::from(*by > 0.0_f64).saturating_sub(i64::from(*by < 0.0_f64))
            }
            Operand::Const(Constant::PyInt(by)) => by.parse::<i64>().ok()?.signum(),
            _ => return None,
        };
        match (op, by) {
            (BinOp::Add, 1) | (BinOp::Sub, -1) => Some(true),
            (BinOp::Add, -1) | (BinOp::Sub, 1) => Some(false),
            _ => None,
        }
    }

    /// Whether every turn passes `block` exactly once.
    fn runs_each_turn(&self, block: usize) -> bool {
        let head = self.natural.head;
        block == head
            || (!self.reached(head, Some(block)).contains(&head)
                && !self.reached(block, None).contains(&block))
    }

    /// Whether a turn reads `local` after the step at `position`. The head belongs to no turn.
    pub(super) fn reads_after(&self, position: usize, local: LocalId) -> bool {
        let Some(from) = self.steps.get(position).map(|step| step.block) else {
            return false;
        };
        let ahead = self.reached(from, None);
        self.steps.iter().enumerate().any(|(at, step)| {
            let mut is_read = false;
            if step.block != self.natural.head
                && (ahead.contains(&step.block) || (step.block == from && at > position))
            {
                step.read_locals(|read| is_read |= read == local);
            }
            is_read
        })
    }

    /// The blocks that a turn can come to after `from`, without `avoided`. The head of the
    /// next turn is one of them, and ends the walk.
    fn reached(&self, from: usize, avoided: Option<usize>) -> HashSet<usize> {
        let mut ahead = vec![from];
        let mut found = HashSet::new();
        while let Some(block) = ahead.pop() {
            let from_here = self.body.blocks.get(block);
            let end = from_here.and_then(|own| own.terminator.as_ref());
            for to in end.map_or_default(Terminator::successors) {
                let next = to.index();
                if Some(next) != avoided
                    && self.natural.blocks.contains(&next)
                    && found.insert(next)
                    && next != self.natural.head
                {
                    ahead.push(next);
                }
            }
        }
        found
    }

    /// How the loop comes to its end.
    pub(super) fn counting(&self, mir: &Mir) -> Result<Counting, Endless> {
        let head = self.body.blocks.get(self.natural.head);
        let Some(Terminator::Switch {
            cond, then_block, ..
        }) = head.and_then(|own| own.terminator.as_ref())
        else {
            return Err(self.endless());
        };
        let asked = cond
            .local()
            .and_then(|flag| self.only_write(flag))
            .filter(|step| step.block == self.natural.head)
            .and_then(Step::value)
            .filter(|_| self.natural.blocks.contains(&then_block.index()));
        match asked {
            Some(Rvalue::PyCollectionOp {
                method: PyCollectionMethod::RangeHasNext,
                receiver,
                ..
            }) => receiver
                .local()
                .filter(|range| !self.is_written(*range))
                .map(Counting::Range)
                .ok_or(Endless::NoEnd),
            Some(Rvalue::Binary { op, lhs, rhs }) => {
                let (counter, end, goes_up) = match op {
                    BinOp::Lt | BinOp::Lte => (lhs, rhs, true),
                    BinOp::Gt | BinOp::Gte => (lhs, rhs, false),
                    _ => return Err(self.endless()),
                };
                let first = self.counts(mir, counter, end, goes_up);
                match self.counts(mir, end, counter, !goes_up) {
                    Ok(other) if first.is_err() => Ok(other),
                    _ => first,
                }
            }
            _ => Err(self.endless()),
        }
    }

    /// Whether `counter` goes up, or down, to an `end` that no turn changes.
    fn counts(
        &self,
        mir: &Mir,
        counted: &Operand,
        end: &Operand,
        goes_up: bool,
    ) -> Result<Counting, Endless> {
        let Some(counter) = counted.local() else {
            return Err(Endless::NoEnd);
        };
        if self.step_of(counter) != Some(goes_up) {
            // Counted in one place and changed in another, or not counted at all.
            let adds = |step: &Step<'_>| {
                matches!(step.act, Act::Value(Rvalue::Binary { op: BinOp::Add | BinOp::Sub, lhs, rhs: Operand::Const(_) })
                    if lhs.local() == Some(counter))
            };
            let is_counted = self.writes(counter).any(adds) && self.writes(counter).count() > 1;
            return Err(if is_counted {
                Endless::Changes(counter)
            } else {
                self.endless()
            });
        }
        self.fixed(mir, end, counter).map_err(Endless::Changes)?;
        Ok(Counting::Steps(counter))
    }

    /// A loop that asks an iterator, or one that does not count.
    fn endless(&self) -> Endless {
        let asks = |step: &Step<'_>| {
            matches!(
                step.value(),
                Some(
                    Rvalue::CollectionNext { .. }
                        | Rvalue::CheckedCollectionNext { .. }
                        | Rvalue::CollectionAt { .. }
                        | Rvalue::WalkGoesOn { .. }
                        | Rvalue::GeneratorNext { .. }
                        | Rvalue::GeneratorDone { .. }
                )
            )
        };
        if self.steps.iter().any(asks) {
            Endless::NotAList
        } else {
            Endless::NoEnd
        }
    }

    /// Whether `operand` is the same in every turn. The error is the variable that changes.
    fn fixed(&self, mir: &Mir, operand: &Operand, counter: LocalId) -> Result<(), LocalId> {
        let place = match operand {
            Operand::Const(_) => return Ok(()),
            Operand::Copy(place) | Operand::Move(place) => place,
        };
        match place {
            Place::Local(local) => {
                if !self.is_written(*local) {
                    return Ok(());
                }
                let value = self
                    .only_write(*local)
                    .filter(|write| write.block == self.natural.head)
                    .and_then(Step::value)
                    .filter(|value| value.works_on_any_thread())
                    .ok_or(*local)?;
                if let Rvalue::Len { operand: measured } = value
                    && let Some(list) = measured.local()
                    && self.grows(mir, list, counter)
                {
                    return Err(list);
                }
                let mut answer = Ok(());
                value.reads(|read| {
                    if answer.is_ok() {
                        answer = self.fixed(mir, read, counter);
                    }
                });
                answer
            }
            Place::Field { base, .. } if !self.is_written(*base) => Ok(()),
            Place::Index { base, index, .. } if !self.is_written(*base) => {
                let stores = |step: &Step<'_>| matches!(step.act, Act::Store(Place::Index { base: to, .. }, _) if to == base);
                if self.grows(mir, *base, counter) || self.steps.iter().any(stores) {
                    return Err(*base);
                }
                self.fixed(mir, index, counter)
            }
            Place::Field { base, .. } | Place::Index { base, .. } => Err(*base),
            Place::Global { .. } => Ok(()),
        }
    }

    /// Whether a turn can change how long `list` is. A write at the counter of the loop is
    /// inside it.
    fn grows(&self, mir: &Mir, list: LocalId, counter: LocalId) -> bool {
        let is_list = self
            .body
            .local_decl(list)
            .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::List(_))));
        self.steps.iter().any(|step| {
            let changes = step.value().and_then(Rvalue::mutated_receiver);
            changes.and_then(Operand::local) == Some(list)
                || matches!(step.act, Act::Store(Place::Index { base, index, .. }, _)
                    if *base == list && is_list && !self.is_counter(index, counter))
        })
    }

    /// The variable that gets the next number of the Python `range`.
    pub(super) fn number_of(&self, range: LocalId) -> Option<LocalId> {
        let gives = |step: &&Step<'mir>| {
            matches!(step.value(), Some(Rvalue::PyCollectionOp { method: PyCollectionMethod::RangeNext, receiver, .. })
                if receiver.local() == Some(range))
        };
        let number = self.steps.iter().find(gives)?.dest?;
        self.only_write(number).map(|_| number)
    }

    /// Whether `operand` is the number of the turn.
    pub(super) fn is_counter(&self, operand: &Operand, counter: LocalId) -> bool {
        let Some(local) = operand.local() else {
            return false;
        };
        let copied = || match self.only_write(local)?.act {
            Act::Value(
                Rvalue::Use(from)
                | Rvalue::PrimitiveCast {
                    op: PrimitiveCastOp::ToFloat | PrimitiveCastOp::ToInt,
                    operand: from,
                },
            ) => from.local(),
            _ => None,
        };
        local == counter || copied() == Some(counter)
    }

    /// The loops inside it.
    pub(super) fn inner(&self) -> Vec<Self> {
        let all = naturals(self.body).into_iter();
        all.filter(|one| one.head != self.natural.head && self.natural.blocks.contains(&one.head))
            .map(|one| Region::of(self.body, one))
            .collect()
    }

    /// The blocks that can come before the loop, up to one that writes `local`.
    pub(super) fn before(&self, local: LocalId) -> BTreeSet<usize> {
        let graph = FlowGraph::of_terminators(self.body.blocks, self.body.entry.index());
        let predecessors = graph.predecessors();
        let writes = |block: usize| {
            steps(self.body, block)
                .iter()
                .any(|step| step.dest == Some(local))
        };
        let mut ahead = vec![self.natural.head];
        let mut found = self.natural.blocks.clone();
        while let Some(block) = ahead.pop() {
            for before in predecessors.get(block).into_iter().flatten() {
                if found.insert(*before) && !writes(*before) {
                    ahead.push(*before);
                }
            }
        }
        found
    }
}
