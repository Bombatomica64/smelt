//! What a turn may do: read plain values, write its own, and call what does the same.

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "what is not named here is refused, or does not concern the question"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::{BinOp, ListCallbackOp, PyNumericOp, Span, Symbol, Type, TypeId};
use smelt_stdlib::{StdlibClass, typescript_stdlib_class};

use super::shape::{Act, Counting, Endless, Region, Step, naturals, steps};
use super::{Fold, Kept, Piece, Shape, SplitLoop, Stop, Why};
use super::{folds, piece};
use crate::columns::fields_of;
use crate::format::op_name;
use crate::int_bools::{declared_field, int_holds_member, place_ty};
use crate::{
    BasicBlock, BodyOwner, BuiltinFn, Callee, Constant, FuncId, HirOrigin, LocalId, LocalKind, Mir,
    MirBody, MirClosure, MirFunction, Operand, Place, ReadOnlyArguments, Rvalue, Terminator,
};

/// What a type is for a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Plain {
    /// A number, a boolean, an absent value, or a record, tuple or optional of such.
    Value,
    /// A list of plain values.
    List,
    /// A typed array.
    Bytes,
    /// A Python `range`, which a turn may make for itself.
    Range,
    /// Something else, or a list or a record with it inside.
    No(Kept, bool),
}

/// A function, and whether it was given lists of the loop.
type Called = (FuncId, bool);

/// What a function does, with all that it calls.
#[derive(Debug, Clone, Copy, Default)]
struct Does {
    /// Whether it has a loop, or the time of its turn has no known limit.
    has_loop: bool,
    /// How long it takes at most without its loops, in nanoseconds.
    nanoseconds: u32,
    /// Whether it can throw, or leave the marked loop.
    can_stop: bool,
}

impl Does {
    /// Adds `nanoseconds` to the time it takes.
    const fn takes(&mut self, nanoseconds: u32) {
        self.nanoseconds = self.nanoseconds.saturating_add(nanoseconds);
    }

    /// How long it takes at most, which for a loop nobody knows.
    const fn time(self) -> u32 {
        if self.has_loop {
            u32::MAX
        } else {
            self.nanoseconds
        }
    }
}

/// One reading of a loop and of all that it calls.
pub(super) struct Reading<'mir, 'ask> {
    /// The program.
    pub(super) mir: &'mir Mir,
    /// Whether the records of a type are stored without a handle.
    is_direct: &'ask dyn Fn(Symbol) -> bool,
    /// The variables of the module that were read.
    globals: BTreeSet<u32>,
    /// Whether a Python `int` of the program may be a member of an enum.
    holds_members: bool,
    /// Which arguments a function only reads.
    read_only: &'ask ReadOnlyArguments,
    /// The functions that were read, and whether they were given lists of the loop.
    known: HashMap<Called, Does>,
    /// Those being read.
    open: Vec<BodyOwner>,
    /// What the body being read does.
    does: Does,
    /// The first function with a loop that the turn itself calls.
    looping: Option<(String, Span)>,
}

/// The code that is being read, and what in it comes from elsewhere.
pub(super) struct Scope<'mir> {
    /// The body it is in.
    pub(super) body: MirBody<'mir>,
    /// What it does.
    pub(super) steps: Vec<Step<'mir>>,
    /// The locals that hold what was there before the turn.
    outside: HashSet<LocalId>,
    /// The locals of no static type that only ever get a number or a boolean.
    numbers: HashSet<LocalId>,
    /// The blocks that only lead to a `throw`: what they make is thrown away.
    throwing: HashSet<usize>,
    /// Whether it is the body of a loop, and not of a function.
    is_loop: bool,
    /// The number that a Python `range` gives each turn of this loop.
    number: Option<LocalId>,
    /// The name of the function, when the turn calls it.
    callee: Option<String>,
}

impl<'mir> Scope<'mir> {
    /// Whether `local` holds what was there before the turn.
    pub(super) fn is_outside(&self, local: LocalId) -> bool {
        self.outside.contains(&local)
    }

    /// The steps that write `local`.
    pub(super) fn writes(&self, local: LocalId) -> impl Iterator<Item = &Step<'mir>> {
        self.steps
            .iter()
            .filter(move |step| step.dest == Some(local))
    }

    /// The one value that `local` gets.
    pub(super) fn value_of(&self, local: LocalId) -> Option<&'mir Rvalue> {
        let mut own = self.writes(local);
        let first = own.next()?.value();
        first.filter(|_| own.next().is_none())
    }

    /// Whether `operand` is the number that a `range` gives the turn, or the place of a list
    /// at that number.
    pub(super) fn is_number(&self, operand: &Operand) -> bool {
        let Some(local) = operand.local() else {
            return false;
        };
        let place = self
            .value_of(local)
            .filter(|value| !matches!(value, Rvalue::PythonListRead { .. }));
        self.number == Some(local) || place.is_some_and(|value| self.is_at_number(value))
    }

    /// Whether `value` throws only where a list has no element for the turn. A piece is for
    /// turns that all have one, and the ordinary loop for the others.
    fn is_at_number(&self, value: &Rvalue) -> bool {
        match value {
            Rvalue::PyNumericCall {
                op: PyNumericOp::ToIndex,
                args,
            } => args
                .iter()
                .all(|arg| arg.local().is_some() && arg.local() == self.number),
            Rvalue::PythonListRead { list, index } | Rvalue::PyListStoreAt { list, index } => {
                list.local().is_some_and(|own| self.is_outside(own)) && self.is_number(index)
            }
            _ => false,
        }
    }

    /// `why` at `at`, in the function that this is.
    pub(super) fn stop(&self, why: Why, at: Span) -> Stop {
        Stop {
            why,
            at: Some(at),
            callee: self.callee.clone(),
        }
    }
}

/// The closure that `value` calls for each element of a list.
pub(super) fn callback<'mir>(
    mir: &'mir Mir,
    body: MirBody<'_>,
    value: &Rvalue,
) -> Option<&'mir MirClosure> {
    let called = called(value)?.local()?;
    let made = (0..body.blocks.len())
        .flat_map(|block| steps(body, block))
        .filter(|step| step.dest == Some(called));
    let mut closures = made.map(|step| match step.act {
        Act::Value(Rvalue::Closure { id, .. }) => mir.closure(*id),
        _ => None,
    });
    let first = closures.next()??;
    closures.next().is_none().then_some(first)
}

/// The function that `value` calls for each element of a list.
const fn called(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::ListCallback { callback, .. } | Rvalue::ListReduce { callback, .. } => {
            Some(callback)
        }
        Rvalue::ClosureCall { callee, .. } => Some(callee),
        _ => None,
    }
}

/// The blocks of `blocks` from which no way leads to a `return`.
fn only_throwing(blocks: &[BasicBlock]) -> HashSet<usize> {
    let ends = |block: &BasicBlock| matches!(block.terminator, Some(Terminator::Return(_)));
    let mut returning: HashSet<usize> = (0..)
        .zip(blocks)
        .filter(|(_, block)| ends(block))
        .map(|(position, _)| position)
        .collect();
    loop {
        let before = returning.len();
        for (position, block) in (0..).zip(blocks) {
            let next = block.terminator.as_ref().map(Terminator::successors);
            if next
                .into_iter()
                .flatten()
                .any(|to| returning.contains(&to.index()))
            {
                returning.insert(position);
            }
        }
        if returning.len() == before {
            break;
        }
    }
    (0..blocks.len())
        .filter(|block| !returning.contains(block))
        .collect()
}

/// Whether `value` only puts together what a `throw` takes, and touches nothing else.
const fn makes_thrown(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::Use(_)
            | Rvalue::Binary { .. }
            | Rvalue::Dict(_)
            | Rvalue::Struct { .. }
            | Rvalue::UnknownCast { .. }
            | Rvalue::ErrorNew { .. }
            | Rvalue::PrimitiveCast { .. }
            | Rvalue::PyExceptionNew { .. }
            | Rvalue::PyFormat { .. }
            | Rvalue::PyStr { .. }
    )
}

impl<'mir, 'ask> Reading<'mir, 'ask> {
    /// A reading of a loop of `mir`.
    pub(super) fn new(
        mir: &'mir Mir,
        is_direct: &'ask dyn Fn(Symbol) -> bool,
        read_only: &'ask ReadOnlyArguments,
    ) -> Self {
        Self {
            mir,
            is_direct,
            holds_members: int_holds_member(mir),
            read_only,
            globals: BTreeSet::new(),
            known: HashMap::new(),
            open: Vec::new(),
            does: Does::default(),
            looping: None,
        }
    }

    /// Whether the loop `region` can be split.
    pub(super) fn blocks(mut self, region: &Region<'mir>) -> Result<SplitLoop, Stop> {
        let body = region.body;
        let counting = region.counting(self.mir).map_err(|endless| {
            let (why, at) = match endless {
                Endless::NoEnd => (Why::NoEnd, None),
                Endless::NotAList => (Why::NotAList, None),
                Endless::Changes(local) => (
                    Why::ChangesEnd(self.subject(body, local)),
                    region.change_of(local),
                ),
            };
            Stop {
                why,
                at,
                callee: None,
            }
        })?;
        let everywhere = (0..).map(LocalId).take(body.locals.len());
        let outside = everywhere
            .filter(|local| !region.is_written(*local))
            .collect();
        let mut scope = self.scope(body, region.steps.clone(), outside);
        scope.is_loop = true;
        if let Counting::Range(range) = counting {
            scope.number = region.number_of(range);
        }
        folds::results(&self, &scope)?;
        for inner in region.inner() {
            self.ends(&scope, &inner)?;
        }
        self.steps(&scope)?;
        let folds = folds::of_loop(&self, &scope, region, counting)?;
        self.does.can_stop |= region.leaves_early();
        let shape = Shape::Blocks {
            head: region.natural.head,
            blocks: region.natural.blocks.clone(),
            counting,
        };
        let mut piece = piece::of(self.mir, region, counting, &folds);
        if let Some(own) = &mut piece {
            own.nanoseconds = self.does.time();
            let given = self.known.keys().filter(|(_, is_given)| *is_given);
            own.on_slices = given.map(|(id, _)| *id).collect();
        }
        self.finish(body.owner, shape, folds, piece)
    }

    /// Whether the method of a list that gives `result` can be split.
    pub(super) fn method(
        mut self,
        body: MirBody<'mir>,
        result: LocalId,
    ) -> Result<SplitLoop, Stop> {
        let all = (0..body.blocks.len()).flat_map(|block| steps(body, block));
        let found = all
            .filter(|step| step.dest == Some(result))
            .find_map(|step| {
                let value = step.value()?;
                Some((step, value, callback(self.mir, body, value)?))
            });
        let Some((step, value, closure)) = found else {
            return Err(Stop {
                why: Why::UnknownCall,
                at: None,
                callee: None,
            });
        };
        let everywhere = (0..).map(LocalId).take(body.locals.len());
        let around = self.scope(body, Vec::new(), everywhere.collect());
        let called = called(value);
        let mut lists = Ok(());
        value.reads(|operand| {
            if lists.is_ok() && Some(operand) != called {
                lists = self.operand(&around, operand);
            }
        });
        lists.map_err(|why| Stop::new(why, step.at))?;
        let turn = self.scope_of(closure.as_mir_body(), true);
        folds::results(&self, &turn)?;
        let folds = folds::of_method(&self, &turn, value)?;
        self.body(&turn)?;
        let is_sought = matches!(
            value,
            Rvalue::ListCallback {
                op: ListCallbackOp::Some
                    | ListCallbackOp::Every
                    | ListCallbackOp::Find
                    | ListCallbackOp::FindIndex
                    | ListCallbackOp::FindLast
                    | ListCallbackOp::FindLastIndex,
                ..
            }
        );
        self.does.can_stop |= is_sought;
        self.finish(body.owner, Shape::Method(result), folds, None)
    }

    /// The answer, once nothing in the turn prevents it.
    fn finish(
        self,
        owner: BodyOwner,
        shape: Shape,
        folds: Vec<Fold>,
        made: Option<Piece>,
    ) -> Result<SplitLoop, Stop> {
        let can_stop = self.does.can_stop;
        if let Some((callee, at)) = self.looping.filter(|_| can_stop) {
            return Err(Stop::new(Why::LoopInCall(callee), at));
        }
        let piece = made.filter(|_| !can_stop && self.globals.is_empty());
        Ok(SplitLoop {
            owner,
            shape,
            folds,
            globals: self.globals,
            can_stop,
            piece,
        })
    }

    /// The code `steps` of `body`, where the locals `outside` come from before the turn.
    fn scope(
        &self,
        body: MirBody<'mir>,
        steps: Vec<Step<'mir>>,
        outside: HashSet<LocalId>,
    ) -> Scope<'mir> {
        let mut scope = Scope {
            body,
            steps,
            outside,
            numbers: HashSet::new(),
            throwing: HashSet::new(),
            is_loop: false,
            number: None,
            callee: None,
        };
        let dests: HashSet<LocalId> = scope.steps.iter().filter_map(|step| step.dest).collect();
        for dest in dests {
            let ty = body
                .local_decl(dest)
                .and_then(|decl| self.mir.types.get(decl.ty));
            let is_number = |step: &Step<'_>| match step.act {
                Act::Value(Rvalue::Use(Operand::Const(Constant::Float(_) | Constant::Bool(_)))) => {
                    true
                }
                Act::Value(Rvalue::Use(Operand::Copy(place) | Operand::Move(place))) => {
                    place_ty(self.mir, body, place)
                        .is_some_and(|own| self.plain(own) == Plain::Value)
                }
                _ => false,
            };
            if matches!(ty, Some(Type::Unknown)) && scope.writes(dest).all(is_number) {
                scope.numbers.insert(dest);
            }
        }
        // Another name of something outside, which a turn takes once and does not change.
        loop {
            let known = scope.outside.len();
            let named: Vec<LocalId> = scope
                .steps
                .iter()
                .filter_map(|step| step.dest)
                .filter(|dest| self.names_outside(&scope, *dest))
                .collect();
            scope.outside.extend(named);
            if scope.outside.len() == known {
                return scope;
            }
        }
    }

    /// Whether all that `local` gets is an object or a list that `scope` has from outside.
    fn names_outside(&self, scope: &Scope<'mir>, local: LocalId) -> bool {
        let ty = scope.body.local_decl(local).map(|decl| decl.ty);
        ty.is_some_and(|own| self.plain(own) != Plain::Value)
            && match scope.value_of(local) {
                Some(Rvalue::Use(
                    Operand::Copy(Place::Local(from) | Place::Field { base: from, .. })
                    | Operand::Move(Place::Local(from) | Place::Field { base: from, .. }),
                )) => scope.is_outside(*from),
                Some(Rvalue::GlobalGet { .. }) => true,
                _ => false,
            }
    }

    /// The whole of `body`, a function or a closure. What a closure captures is from outside
    /// the turn if `captures_outside`.
    fn scope_of(&self, body: MirBody<'mir>, captures_outside: bool) -> Scope<'mir> {
        let captures = body.captures.iter().filter(|_| captures_outside);
        let outside = captures.filter_map(|capture| capture.target_local);
        self.whole(body, outside.collect())
    }

    /// The whole of `body`, where the locals `outside` come from before the turn.
    fn whole(&self, body: MirBody<'mir>, outside: HashSet<LocalId>) -> Scope<'mir> {
        let all = (0..body.blocks.len()).flat_map(|block| steps(body, block));
        let mut scope = self.scope(body, all.collect(), outside);
        scope.throwing = only_throwing(body.blocks);
        scope
    }

    /// Reads a whole function or closure.
    fn body(&mut self, scope: &Scope<'mir>) -> Result<(), Stop> {
        for capture in scope.body.captures {
            let is_written = |local| scope.writes(local).next();
            if let Some(step) = capture.target_local.and_then(is_written) {
                let why = Why::WritesShared(self.name(capture.symbol));
                return Err(scope.stop(why, step.at));
            }
        }
        for natural in naturals(scope.body) {
            self.does.has_loop = true;
            self.ends(scope, &Region::of(scope.body, natural))?;
        }
        self.steps(scope)
    }

    /// Whether the loop `inner`, which is in a turn, counts to an end.
    fn ends(&self, scope: &Scope<'mir>, inner: &Region<'mir>) -> Result<(), Stop> {
        let head = inner.steps.first().map(|step| step.at);
        if inner.counting(self.mir).is_ok() {
            return Ok(());
        }
        Err(Stop {
            why: Why::MayNotEnd,
            at: head,
            callee: scope.callee.clone(),
        })
    }

    /// Reads each step of `scope`.
    fn steps(&mut self, scope: &Scope<'mir>) -> Result<(), Stop> {
        for step in &scope.steps {
            self.does.takes(step.value().map_or(0, piece::cost));
            if self.may_be_long(scope, step) {
                self.does.takes(u32::MAX);
            }
            let answer = if scope.throwing.contains(&step.block) && self.is_thrown(scope, step) {
                self.does.can_stop = true;
                Ok(())
            } else {
                self.step(scope, step)
            };
            answer.map_err(|found| match found {
                Found::Here(why) => scope.stop(why, step.at),
                Found::There(stop) => stop,
            })?;
        }
        Ok(())
    }

    /// Whether `step` takes as long as its numbers have digits, more than once.
    fn may_be_long(&self, scope: &Scope<'mir>, step: &Step<'mir>) -> bool {
        let ty = step.dest.and_then(|dest| scope.body.local_decl(dest));
        matches!(step.value(), Some(Rvalue::Binary { op: BinOp::Mul, .. }))
            && ty.is_some_and(|own| self.mir.types.get(own.ty) == Some(&Type::PyInt))
    }

    /// Whether `step` only makes what is thrown away on a thread that is no main thread.
    fn is_thrown(&self, scope: &Scope<'mir>, step: &Step<'mir>) -> bool {
        let is_made = |operand: &Operand| match operand {
            Operand::Const(_) => true,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                scope
                    .writes(*local)
                    .all(|write| scope.throwing.contains(&write.block))
                    && scope.writes(*local).next().is_some()
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        };
        let mut takes_plain = true;
        step.reads(|operand| {
            takes_plain &= is_made(operand) || self.operand(scope, operand).is_ok();
        });
        takes_plain
            && match step.act {
                Act::End(_) | Act::Call(Callee::Builtin(BuiltinFn::PanicThrow), ..) => true,
                Act::Store(..) => false,
                _ => step.value().is_some_and(makes_thrown),
            }
    }

    /// Whether `step` may run on any thread.
    fn step(&mut self, scope: &Scope<'mir>, step: &Step<'mir>) -> Result<(), Found> {
        let called = match step.act {
            Act::Call(Callee::Indirect(own), ..) => Some(own),
            _ => step.value().and_then(called),
        };
        let mut answer = Ok(());
        step.reads(|operand| {
            let is_thrown = matches!(step.act, Act::End(Terminator::Throw(_)));
            if answer.is_ok() && Some(operand) != called && !is_thrown {
                answer = self.operand(scope, operand);
            }
            self.does.can_stop |= operand.place().is_some_and(Place::requires_element);
        });
        answer?;
        match step.act {
            Act::Value(value) => self.value(scope, value)?,
            Act::Store(place, value) => {
                self.value(scope, value)?;
                self.target(scope, place)?;
            }
            Act::Entry(base) => {
                return Err(Why::WritesShared(self.subject(scope.body, base)).into());
            }
            Act::Wait => return Err(Why::Waits.into()),
            Act::End(end) => self.does.can_stop |= matches!(end, Terminator::Throw(_)),
            Act::Call(callee, args, unwind) => {
                // A handler around the marked loop ends it. One in the turn goes on.
                let is_here = |block: usize| {
                    !scope.is_loop || scope.steps.iter().any(|own| own.block == block)
                };
                if unwind.is_some_and(|handler| is_here(handler.catch_block.index())) {
                    return Err(Why::Operation("catch".to_owned()).into());
                }
                match callee {
                    Callee::Op(value, _) => self.value(scope, value)?,
                    Callee::Static(id, _) => self.call(scope, *id, args, step)?,
                    Callee::Builtin(BuiltinFn::ConsoleLog { .. }) => {
                        return Err(Why::Operation("console.log".to_owned()).into());
                    }
                    Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => {
                        return Err(Why::UnknownCall.into());
                    }
                }
            }
        }
        let Some(dest) = step.dest else { return Ok(()) };
        let is_function = matches!(step.act, Act::Value(Rvalue::Closure { .. }));
        if is_function || scope.is_outside(dest) || scope.numbers.contains(&dest) {
            return Ok(());
        }
        let ty = scope.body.local_decl(dest).map(|decl| decl.ty);
        match ty.map(|own| self.plain(own)) {
            Some(Plain::No(kept, holds)) => {
                let name = self.place_name(scope, &Place::Local(dest));
                Err(Why::Value { name, holds, kept }.into())
            }
            _ => Ok(()),
        }
    }

    /// Whether `value` may be worked out on any thread, its operands apart.
    fn value(&mut self, scope: &Scope<'mir>, value: &'mir Rvalue) -> Result<(), Found> {
        self.does.can_stop |= (value.is_fallible() && !scope.is_at_number(value))
            || matches!(value, Rvalue::PresentValue { .. });
        let object = || Why::Value {
            name: None,
            holds: false,
            kept: Kept::Object,
        };
        match value {
            Rvalue::Await(_) | Rvalue::GeneratorYield { .. } => return Err(Why::Waits.into()),
            Rvalue::GlobalSet { global, .. } | Rvalue::GlobalTextPush { global, .. } => {
                return Err(Why::WritesGlobal(self.global_name(*global)).into());
            }
            Rvalue::GlobalGet { global } => {
                return self.global(scope, *global).map_err(Found::Here);
            }
            Rvalue::UnionMethod { .. }
            | Rvalue::BoundMethod { .. }
            | Rvalue::ClosureCall { .. } => {
                return Err(Why::UnknownCall.into());
            }
            Rvalue::Dict(_) | Rvalue::Set(_) | Rvalue::ExternalClassInstance { .. } => {
                return Err(object().into());
            }
            _ if !value.works_on_any_thread() => {
                return Err(Why::Operation(op_name(value)).into());
            }
            _ => {}
        }
        if called(value).is_some() {
            let closure = callback(self.mir, scope.body, value).ok_or(Why::UnknownCall)?;
            for capture in &closure.captures {
                let source = capture.source_local;
                let holds = scope
                    .body
                    .local_decl(source)
                    .map(|decl| self.plain(decl.ty));
                if scope.is_outside(source) && holds != Some(Plain::Value) {
                    let list = self.subject(scope.body, source);
                    return Err(Why::HandsList(list, op_name(value)).into());
                }
            }
            let mut own = self.scope_of(closure.as_mir_body(), false);
            own.callee.clone_from(&scope.callee);
            self.body(&own).map_err(Found::There)?;
        }
        if let Some(list) = value.mutated_receiver().and_then(Operand::local)
            && scope.is_outside(list)
            // What a marked loop pushes to is looked at as a fold.
            && !(scope.is_loop && matches!(value, Rvalue::ListPush { .. }))
        {
            return Err(Why::WritesShared(self.subject(scope.body, list)).into());
        }
        Ok(())
    }

    /// Whether the turn may write `place`.
    fn target(&self, scope: &Scope<'mir>, place: &Place) -> Result<(), Found> {
        match place {
            Place::Global { base, .. } => Err(Why::WritesGlobal(self.global_name(*base)).into()),
            // Made in the turn. What the loop writes at the number of the turn is a fold.
            Place::Index { base, .. } if scope.is_loop || !scope.is_outside(*base) => Ok(()),
            Place::Field { base, .. }
                if scope.writes(*base).next().is_some()
                    && scope
                        .writes(*base)
                        .all(|write| matches!(write.act, Act::Value(Rvalue::Struct { .. }))) =>
            {
                Ok(())
            }
            Place::Local(base) | Place::Index { base, .. } | Place::Field { base, .. } => {
                Err(Why::WritesShared(self.subject(scope.body, *base)).into())
            }
        }
    }

    /// Whether `function` can have a second body that gets its lists as slices, for the call
    /// with `args` in `scope`: it only reads them, and uses each for nothing but an element,
    /// the length, or such a call of its own.
    fn takes_slices(
        &self,
        scope: &Scope<'mir>,
        function: &'mir MirFunction,
        args: &[Operand],
    ) -> bool {
        let body = function.as_mir_body();
        let all = || (0..body.blocks.len()).flat_map(|block| steps(body, block));
        let is_list = |local: LocalId| {
            let ty = body
                .local_decl(local)
                .and_then(|decl| self.mir.types.get(decl.ty));
            matches!(ty, Some(Type::List(_)))
        };
        matches!(function.origin, HirOrigin::Body(_))
            && function.rest.is_none()
            && function.params.len() == args.len()
            && function
                .params
                .iter()
                .zip(args)
                .enumerate()
                .all(|(index, (param, arg))| {
                    let given = arg.local().filter(|local| scope.is_outside(*local));
                    let ty = given
                        .and_then(|local| scope.body.local_decl(local))
                        .map(|decl| decl.ty);
                    !is_list(*param)
                        || (ty == body.local_decl(*param).map(|decl| decl.ty)
                            && self
                                .read_only
                                .argument_is_read_only(function.id, index, args.len())
                            && piece::reads_as_slice(all(), *param))
                })
    }

    /// Whether the function `id` may be called with `args`.
    fn call(
        &mut self,
        scope: &Scope<'mir>,
        id: FuncId,
        args: &[Operand],
        step: &Step<'mir>,
    ) -> Result<(), Found> {
        let owner = BodyOwner::Function(id);
        let function = self.mir.function(id).ok_or(Why::UnknownCall)?;
        let name = self.name(function.name);
        let given = args.iter().find_map(|arg| {
            let list = arg.local().filter(|local| scope.is_outside(*local))?;
            let kind = self.plain(scope.body.local_decl(list)?.ty);
            matches!(kind, Plain::List | Plain::Bytes).then_some((list, kind))
        });
        if let Some((list, kind)) = &given
            && (*kind == Plain::Bytes || !self.takes_slices(scope, function, args))
        {
            return Err(Why::HandsList(self.subject(scope.body, *list), name).into());
        }
        let is_given = given.is_some();
        if self.open.contains(&owner) {
            return Err(Why::CallsItself(name).into());
        }
        if function.is_async || function.is_generator {
            return Err(Why::Waits.into());
        }
        let does = if let Some(known) = self.known.get(&(id, is_given)) {
            *known
        } else {
            let body = function.as_mir_body();
            let is_list = |param: &LocalId| {
                let ty = body.local_decl(*param).map(|decl| self.plain(decl.ty));
                is_given && ty == Some(Plain::List)
            };
            let lists = function.params.iter().copied().filter(is_list).collect();
            let mut own = self.whole(body, lists);
            own.callee = Some(name.clone());
            self.open.push(owner);
            let around = std::mem::take(&mut self.does);
            self.body(&own).map_err(Found::There)?;
            self.open.pop();
            let does = std::mem::replace(&mut self.does, around);
            self.known.insert((id, is_given), does);
            does
        };
        self.does.takes(does.time());
        if scope.callee.is_some() {
            self.does.has_loop |= does.has_loop;
        } else if does.has_loop {
            self.looping.get_or_insert((name, step.at));
        }
        self.does.can_stop |= does.can_stop;
        Ok(())
    }

    /// Whether the variable `global` of the module may be read.
    fn global(&mut self, scope: &Scope<'mir>, global: u32) -> Result<(), Why> {
        let ty = self.mir.global(global).map(|own| own.ty);
        match ty.map(|own| self.plain(own)) {
            Some(Plain::Value) => {
                self.globals.insert(global);
                Ok(())
            }
            // A list is borrowed before the loop, which a function that is called cannot see.
            Some(Plain::List | Plain::Bytes) if scope.callee.is_none() => Ok(()),
            _ => Err(Why::GlobalValue(self.global_name(global))),
        }
    }

    /// Whether the turn may read `operand`.
    pub(super) fn operand(&self, scope: &Scope<'mir>, operand: &Operand) -> Result<(), Why> {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            let kept = match operand {
                Operand::Const(
                    Constant::String(_) | Constant::StringUnits(_) | Constant::Symbol(_),
                ) => Kept::Text,
                Operand::Const(Constant::BigInt(_)) => Kept::Object,
                _ => return Ok(()),
            };
            return Err(Why::Value {
                name: None,
                holds: false,
                kept,
            });
        };
        let refused = |kept, holds| {
            Err(Why::Value {
                name: self.place_name(scope, place),
                holds,
                kept,
            })
        };
        match place {
            Place::Local(local) => {
                if scope.numbers.contains(local) {
                    return Ok(());
                }
                let Some(decl) = scope.body.local_decl(*local) else {
                    return Err(Why::UnknownCall);
                };
                match self.plain(decl.ty) {
                    Plain::No(kept, holds) => refused(kept, holds),
                    Plain::Range if scope.is_outside(*local) && !scope.is_loop => {
                        refused(Kept::Object, false)
                    }
                    Plain::Value | Plain::List | Plain::Bytes | Plain::Range => Ok(()),
                }
            }
            Place::Field { base, field } => {
                let ty = scope.body.local_decl(*base).map(|decl| decl.ty);
                let owner = ty.and_then(|own| self.mir.types.get(own));
                let Some(Type::Class { name, .. }) = owner else {
                    return self.operand(scope, &Operand::Copy(Place::Local(*base)));
                };
                let is_field = declared_field(self.mir, *name, *field).is_some();
                let is_class = self.mir.class_named(*name).is_some();
                if !is_field || (!is_class && self.mir.declared_getters.may_be(*field)) {
                    return Err(Why::Getter(self.name(*field)));
                }
                // An object from outside is not changed by any turn, so its fields are read
                // once, before the loop.
                if !scope.is_outside(*base) {
                    self.operand(scope, &Operand::Copy(Place::Local(*base)))?;
                }
                match place_ty(self.mir, scope.body, place).map(|own| self.plain(own)) {
                    Some(Plain::No(Kept::Object, false)) | None => Ok(()),
                    Some(Plain::No(kept, holds)) => refused(kept, holds),
                    Some(Plain::Value | Plain::List | Plain::Bytes | Plain::Range) => Ok(()),
                }
            }
            Place::Index { base, index, .. } => {
                self.operand(scope, &Operand::Copy(Place::Local(*base)))?;
                self.operand(scope, index)
            }
            Place::Global { base, .. } => {
                let ty = self.mir.global(*base).map(|own| own.ty);
                match ty.map(|own| self.plain(own)) {
                    Some(Plain::List | Plain::Bytes) if scope.callee.is_none() => Ok(()),
                    _ => Err(Why::GlobalValue(self.global_name(*base))),
                }
            }
        }
    }

    /// What `ty` is for a turn.
    pub(super) fn plain(&self, ty: TypeId) -> Plain {
        self.plain_in(ty, &mut Vec::new())
    }

    /// [`Self::plain`], in a field of the records `inside`.
    fn plain_in(&self, ty: TypeId, inside: &mut Vec<Symbol>) -> Plain {
        let object = || Plain::No(Kept::Object, false);
        let Some(kind) = self.mir.types.get(ty) else {
            return object();
        };
        let mut all = |parts: &[TypeId]| {
            let mut kinds = parts.iter().map(|part| self.plain_in(*part, inside));
            let worst = kinds.find(|part| *part != Plain::Value);
            match worst {
                None => Plain::Value,
                Some(Plain::No(kept, _)) => Plain::No(kept, true),
                Some(_) => Plain::No(Kept::Object, true),
            }
        };
        match kind {
            // A member of an `IntEnum` is an object.
            Type::PyInt if self.holds_members => object(),
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::Variants(_)
            | Type::None(_)
            | Type::Never => Plain::Value,
            Type::Tuple(parts) => all(parts),
            Type::Optional(part, _) => match self.plain_in(*part, inside) {
                Plain::List | Plain::Bytes | Plain::Range => object(),
                own => own,
            },
            Type::List(item) => match all(&[*item]) {
                Plain::Value => Plain::List,
                other => other,
            },
            Type::String | Type::PyStr | Type::Symbol | Type::PropKey => {
                Plain::No(Kept::Text, false)
            }
            Type::Unknown | Type::PyValue | Type::IndexedAccess { .. } => {
                Plain::No(Kept::Untyped, false)
            }
            Type::TypeParam { name } => Plain::No(Kept::Generic(self.name(*name)), false),
            Type::Union(_) => Plain::No(Kept::Several, false),
            Type::Class { name, .. } => {
                let builtin = self
                    .mir
                    .symbols
                    .get(*name)
                    .and_then(typescript_stdlib_class);
                match builtin {
                    Some(StdlibClass::TypedArray) => return Plain::Bytes,
                    Some(StdlibClass::PyRange) => return Plain::Range,
                    _ => {}
                }
                if !(self.is_direct)(*name) || inside.contains(name) {
                    return object();
                }
                inside.push(*name);
                let fields: Vec<TypeId> = fields_of(self.mir, *name)
                    .iter()
                    .map(|own| own.ty)
                    .collect();
                let parts = fields.iter().map(|field| self.plain_in(*field, inside));
                let worst = parts.into_iter().find(|part| *part != Plain::Value);
                inside.pop();
                match worst {
                    None => Plain::Value,
                    Some(Plain::No(kept, _)) => Plain::No(kept, true),
                    Some(_) => Plain::No(Kept::Object, true),
                }
            }
            Type::BigInt
            | Type::Mapped(_)
            | Type::Set(_)
            | Type::Dict(..)
            | Type::JsMap(..)
            | Type::Function(_)
            | Type::Future(_)
            | Type::Generator { .. }
            | Type::GeneratorResult { .. } => object(),
        }
    }

    /// `symbol` as the source writes it.
    pub(super) fn name(&self, symbol: Symbol) -> String {
        let written = self
            .mir
            .names
            .get(symbol)
            .or_else(|| self.mir.symbols.get(symbol));
        written.unwrap_or_default().to_owned()
    }

    /// The name of the variable `global` of the module.
    fn global_name(&self, global: u32) -> String {
        self.mir
            .global(global)
            .map_or_else(String::new, |own| self.name(own.name))
    }

    /// The name of `local` in the source, or the nearest thing to one.
    pub(super) fn subject(&self, body: MirBody<'mir>, local: LocalId) -> String {
        let scope = self.scope(body, Vec::new(), HashSet::new());
        self.place_name(&scope, &Place::Local(local))
            .unwrap_or_else(|| "a list".to_owned())
    }

    /// How the source names `place`.
    fn place_name(&self, scope: &Scope<'mir>, place: &Place) -> Option<String> {
        self.place_name_from(scope.body, place, 8)
    }

    /// [`Self::place_name`], through at most `depth` temporaries.
    fn place_name_from(&self, body: MirBody<'mir>, place: &Place, depth: usize) -> Option<String> {
        match place {
            Place::Local(local) | Place::Index { base: local, .. } => {
                let symbol = match body.local_decl(*local)?.kind {
                    LocalKind::UserBinding(symbol) => Some(symbol),
                    LocalKind::Param { symbol } => symbol,
                    LocalKind::Temp => None,
                };
                let written = symbol.map(|own| self.name(own));
                if let Some(name) = written.filter(|name| !name.starts_with("__smelt")) {
                    return Some(name);
                }
                let all = (0..body.blocks.len()).flat_map(|block| steps(body, block));
                let mut made = all.filter(|step| step.dest == Some(*local));
                let from = made.next()?.value();
                match from.filter(|_| made.next().is_none() && depth > 0)? {
                    Rvalue::Use(Operand::Copy(source) | Operand::Move(source)) => {
                        self.place_name_from(body, source, depth.saturating_sub(1))
                    }
                    Rvalue::GlobalGet { global } => Some(self.global_name(*global)),
                    _ => None,
                }
            }
            Place::Field { base, field } => {
                let owner = self.place_name_from(body, &Place::Local(*base), depth)?;
                Some(format!("{owner}.{}", self.name(*field)))
            }
            Place::Global { base, .. } => Some(self.global_name(*base)),
        }
    }
}

/// A reason, before it is known where it is.
enum Found {
    /// In the step that is read.
    Here(Why),
    /// In a function that the step calls.
    There(Stop),
}

impl From<Why> for Found {
    fn from(why: Why) -> Self {
        Self::Here(why)
    }
}
