//! Which variables of a function a missing value of a type parameter reaches.
//!
//! [`crate::missing_elements`] finds the operations that make one, and this
//! module follows it from there: a copy of a variable that may hold one may,
//! and so may a list it was put in, a function it was given to, and what comes
//! out of either. A variable the walk does not reach holds a value of its
//! declared type, so a question about it has the answer of that value.
//!
//! A variable whose type has no value of a parameter in it, only functions that take
//! or give one (`{ make?: (value: Date) => T }`), holds no missing one either
//! ([`crate::stored_params`]). One is passed through it all the same when it holds a
//! function made here, which may be called with it. A missing `T` is in no variable
//! that only has values of `U`, unless it can become one: by the bound of either
//! (`U extends T`), by a cast, through an erased place, or in a function called.
//!
//! Every operation counts, one this module knows nothing of included: a write to a
//! property, a `Map`, a variable a closure captures, a call of a function another
//! one returned. A function whose body is not known here is a maker of its own
//! ([`crate::missing_elements`]): what it answers may be missing, and so may what
//! is in a container it is given.
//!
//! The walk does not order the operations and keeps no path apart. One
//! operation joins every variable it mentions: a container or a function among
//! them may hold what any other one holds, and the result may too. Reaching too
//! much costs a function its type parameter and never a wrong answer.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the walk is shared with the search and the lifting"
)]

use std::{
    cell::LazyCell,
    collections::{HashMap, HashSet},
};

use smelt_hir::{Symbol, Type, TypeId, TypeParamDef};
use smelt_mir::{
    BasicBlock, BodyOwner, Callee, LocalId, Mir, MirBody, Operand, Read, Rvalue, Statement,
    Terminator, rvalue_mints_fresh_list,
};

use crate::{
    generic_bindings::visit_type_params,
    stored_params::{Kind, StoredKinds, may_hold_function},
};

/// A variable of one body of a function: its own, or a closure's.
pub(crate) type Variable = (BodyOwner, LocalId);

/// What the operations of one function pass between its variables.
#[derive(Debug, Default)]
pub(crate) struct MissingFlow {
    /// The variables each one passes its value to.
    passes: HashMap<Variable, Vec<Variable>>,
    /// The lists each new list took bare values of a type parameter from
    /// ([`Self::passed_to`]).
    taken: HashMap<Variable, Vec<(Variable, Symbol)>>,
    /// What each one has values of in it, by its type.
    storing: HashMap<Variable, HashSet<Kind>>,
    /// What a missing value of each kind may become, in one step.
    ways: HashMap<Kind, HashSet<Kind>>,
    /// Those a function can be in, by their type.
    calling: HashSet<Variable>,
    /// Those that hold a function made here, as it is made.
    made: Vec<Variable>,
    /// The containers such a function answers, each after the variable it is in.
    answered: Vec<(Variable, Variable)>,
    /// Those a called function put one of its own in ([`Self::receive`]).
    received: HashSet<Variable>,
    /// Those that may hold a function made here or in a function called.
    own_functions: HashSet<Variable>,
    /// Those an operation reads that does more than hand them on.
    operated: HashSet<Variable>,
    /// Each container a function made here is given, with the variable that function
    /// is made in, when only a caller of this one calls it.
    lent: HashSet<(Variable, Variable)>,
}

/// Who left a missing value in a variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftBy {
    /// This function, or one it calls.
    Program,
    /// A function given to this one. In a container that a function made here is given,
    /// both the value and the container are the caller's, who asks for itself what comes
    /// back out of it.
    Given,
}

/// Which variables a walk goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Through {
    /// Those that may hold a missing value: what is asked of a variable, and what
    /// a function answers.
    Holding,
    /// Every one that names a type parameter: which of the functions it is given a
    /// function may call with a missing value.
    All,
}

impl MissingFlow {
    /// Add what `body`, whose closures are made in it, passes.
    pub(crate) fn add_body(&mut self, kinds: &StoredKinds<'_>, body: MirBody<'_>) {
        let walk = Walk::new(kinds, body);
        walk.variables(self);
        for block in body.blocks {
            for statement in &block.statements {
                walk.statement(self, statement);
            }
            if let Some(terminator) = &block.terminator {
                walk.terminator(self, terminator);
            }
        }
    }

    /// Find where the functions made here are, once every body is added. A call
    /// through any variable one is in calls it, so what reaches that variable
    /// reaches the function.
    pub(crate) fn settle(&mut self) {
        self.close_ways();
        let made_here = std::mem::take(&mut self.made);
        for made in made_here {
            let mut held_by =
                self.walk([made], LeftBy::Program, |held| self.calling.contains(held));
            held_by.retain(|variable| self.operated.contains(variable));
            if !held_by.is_empty() {
                self.lent.retain(|(_, held)| *held != made);
            }
            self.hold_function(made);
        }
        // The caller has the very container a function answers, and no function by it.
        for (held, container) in std::mem::take(&mut self.answered) {
            self.pass(held, container);
        }
    }

    /// Record that a function made elsewhere, in one called, may be in `variable`;
    /// whether that was not known. It has captured what that function was given and
    /// answers, which the call has joined with `variable`.
    pub(crate) fn receive(&mut self, variable: Variable) -> bool {
        let is_news = self.calling.contains(&variable) && self.received.insert(variable);
        if is_news {
            self.hold_function(variable);
        }
        is_news
    }

    /// The variables [`Self::receive`] was told of.
    pub(crate) const fn received(&self) -> &HashSet<Variable> {
        &self.received
    }

    /// Record that a function is in `first`, and so in all that one passes it to.
    fn hold_function(&mut self, first: Variable) {
        let held_by = self.walk([first], LeftBy::Program, |variable| {
            self.calling.contains(variable)
        });
        for variable in held_by {
            self.pass(variable, first);
            self.own_functions.insert(variable);
        }
    }

    /// The variables `variable` passes its value to. A new list has nothing in common
    /// with the list it took bare values of `T` from: nothing is put in a `T`. One that
    /// may become another type, by a bound (`T extends U[]`) or a cast, is an object
    /// something can be put in, and both lists have it.
    fn passed_to(&self, variable: &Variable, by: LeftBy) -> impl Iterator<Item = Variable> {
        let taken = self.taken.get(variable).into_iter().flatten();
        let shared = taken.filter(|(_, param)| self.is_seen_as_another(*param));
        let passes = self.passes.get(variable).into_iter().flatten().copied();
        let from_here = *variable;
        passes
            .filter(move |to| by == LeftBy::Program || !self.lent.contains(&(from_here, *to)))
            .chain(shared.map(|(from, _)| *from))
    }

    /// Whether a value of the parameter `param` may be seen as one of another type that
    /// has values of a parameter in it, its own included (`T extends T[]`).
    fn is_seen_as_another(&self, param: Symbol) -> bool {
        let becomes = self.ways.get(&Some(param)).into_iter().flatten();
        becomes.flatten().next().is_some()
    }

    /// Whether `variable` may hold a function made here or in a function called.
    pub(crate) fn holds_own_function(&self, variable: &Variable) -> bool {
        self.own_functions.contains(variable)
    }

    /// The variables that `sources` reach `through` others, themselves included.
    pub(crate) fn reached_from(
        &self,
        sources: impl IntoIterator<Item = Variable>,
        by: LeftBy,
        through: Through,
    ) -> HashSet<Variable> {
        match through {
            Through::All => self.walk(sources, by, |_| true),
            Through::Holding => self.holding(sources, by),
        }
    }

    /// The variables that may hold a missing value `sources` do. Each is followed
    /// as one of its own type parameter, and of those it can become.
    fn holding(
        &self,
        sources: impl IntoIterator<Item = Variable>,
        by: LeftBy,
    ) -> HashSet<Variable> {
        let every = LazyCell::new(|| -> HashSet<Kind> {
            self.storing.values().flatten().copied().collect()
        });
        let mut used_up = HashSet::new();
        let mut pending: Vec<(Variable, Kind)> = Vec::new();
        for source in sources {
            // An element read in place is used up in what is made of it
            // (`${items[i]}`), and is passed no further.
            if !self.calling.contains(&source) && !self.storing.contains_key(&source) {
                used_up.insert(source);
            }
            let of = if self.holds_own_function(&source) {
                Some(&*every)
            } else {
                self.storing.get(&source)
            };
            pending.extend(of.into_iter().flatten().map(|kind| (source, *kind)));
        }
        let mut reached = HashSet::new();
        while let Some((variable, kind)) = pending.pop() {
            let stored = self.storing.get(&variable);
            let holds = stored.is_some_and(|kinds| kinds.contains(&kind))
                || self.holds_own_function(&variable);
            if !holds || !reached.insert((variable, kind)) {
                continue;
            }
            for to in self.passed_to(&variable, by) {
                pending.push((to, kind));
                let becomes = self.ways.get(&kind).into_iter().flatten();
                pending.extend(becomes.map(|other| (to, *other)));
            }
        }
        // What is in it with no type is asked as the erased value it is.
        let typed = reached.into_iter().filter(|(_, kind)| kind.is_some());
        used_up.extend(typed.map(|(variable, _)| variable));
        used_up
    }

    /// Record that a value of one of the `declared` parameters may be one of
    /// another by their bounds: a `U extends T` is a `T`, and a guard
    /// (`item is U`) finds that a `T` is one.
    pub(crate) fn add_bounds(&mut self, kinds: &StoredKinds<'_>, declared: &[TypeParamDef]) {
        for param in declared {
            let own = Some(param.name);
            let bound = param.constraint.map(|ty| kinds.of_type(ty));
            for of in bound.into_iter().flatten().flatten().map(Some) {
                self.ways.entry(own).or_default().insert(of);
                self.ways.entry(of).or_default().insert(own);
            }
        }
    }

    /// What a value given in one of `slots` may become in another by this function,
    /// where each is the type a slot has in it and the one it has for a caller.
    pub(crate) fn carried(
        &self,
        types: &StoredKinds<'_>,
        slots: &[(TypeId, TypeId)],
    ) -> Vec<(Kind, Kind)> {
        let kinds: Vec<_> = slots
            .iter()
            .map(|(declared, here)| (types.of_type(*declared), types.of_type(*here)))
            .collect();
        let mut steps = Vec::new();
        for (declared, here) in &kinds {
            let becomes: HashSet<Kind> = declared
                .iter()
                .filter_map(|kind| self.ways.get(kind))
                .flatten()
                .copied()
                .collect();
            for (other, there) in &kinds {
                if !becomes.is_disjoint(other) {
                    steps.extend(
                        here.iter()
                            .flat_map(|from| there.iter().map(|to| (*from, *to))),
                    );
                }
            }
        }
        steps
    }

    /// Add `steps` to what a value may become; whether that is more than before.
    pub(crate) fn add_ways(&mut self, steps: Vec<(Kind, Kind)>) -> bool {
        let mut grows = false;
        for (from, to) in steps {
            grows |= self.ways.entry(from).or_default().insert(to);
        }
        if grows {
            self.close_ways();
        }
        grows
    }

    /// Close what a value may become over every step, once every body is added.
    /// Any value may be put in an erased place.
    fn close_ways(&mut self) {
        for kind in self.storing.values().flatten() {
            self.ways.entry(*kind).or_default().insert(None);
        }
        // Of every kind that has a step, one no variable here stores included: a
        // step that is lost would be found again without end.
        let steps = std::mem::take(&mut self.ways);
        for kind in steps.keys().copied() {
            let mut pending = vec![kind];
            let mut found = HashSet::new();
            while let Some(next) = pending.pop() {
                for other in steps.get(&next).into_iter().flatten() {
                    if found.insert(*other) {
                        pending.push(*other);
                    }
                }
            }
            self.ways.insert(kind, found);
        }
    }

    /// The variables that `sources` reach through those that `keep`, which each
    /// one of them does.
    fn walk(
        &self,
        sources: impl IntoIterator<Item = Variable>,
        by: LeftBy,
        keep: impl Fn(&Variable) -> bool,
    ) -> HashSet<Variable> {
        let mut pending: Vec<Variable> = sources.into_iter().collect();
        let mut reached = HashSet::new();
        while let Some(variable) = pending.pop() {
            if keep(&variable) && reached.insert(variable) {
                pending.extend(self.passed_to(&variable, by));
            }
        }
        reached
    }

    /// Record that the new list `made` took bare values of `param` from `list`.
    fn take(&mut self, made: Option<Variable>, list: Option<Variable>, param: Symbol) {
        if let (Some(from), Some(to)) = (made, list) {
            self.taken.entry(from).or_default().push((to, param));
        }
    }

    /// Record that `from` passes its value to `to`.
    fn pass(&mut self, from: Variable, to: Variable) {
        if from != to {
            self.passes.entry(from).or_default().push(to);
        }
    }
}

/// One body walked.
struct Walk<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// What the values of each type are of.
    kinds: &'mir StoredKinds<'mir>,
    /// The body.
    body: MirBody<'mir>,
    /// The type of each of its locals, when it mentions a type parameter or can hold
    /// a function that takes one, as an erased value can.
    mentioned: Vec<Option<TypeId>>,
}

impl<'mir> Walk<'mir> {
    /// Walk `body`, asking once what the type of each local mentions.
    fn new(kinds: &'mir StoredKinds<'mir>, body: MirBody<'mir>) -> Self {
        let mir = kinds.mir;
        let mentions =
            |ty: &TypeId| visit_type_params(mir, *ty, &mut |_| true) || may_hold_function(mir, *ty);
        let types = body.locals.iter().map(|decl| decl.ty);
        Self {
            mir,
            kinds,
            body,
            mentioned: types.map(|ty| Some(ty).filter(mentions)).collect(),
        }
    }

    /// Record what the types of the body's locals say of them.
    fn variables(&self, flow: &mut MissingFlow) {
        for index in 0..self.body.locals.len() {
            let Ok(local) = u32::try_from(index).map(LocalId) else {
                continue;
            };
            let Some(ty) = self.mentioned_type(local) else {
                continue;
            };
            let stored = self.kinds.of_type(ty);
            if !stored.is_empty() {
                flow.storing.insert((self.body.owner, local), stored);
            }
            if may_hold_function(self.mir, ty) {
                flow.calling.insert((self.body.owner, local));
            }
        }
    }

    /// The variable `local` of the body, when a missing value or a function that
    /// is called with one can be in it.
    fn variable(&self, local: LocalId) -> Option<Variable> {
        self.mentioned_type(local).map(|_| (self.body.owner, local))
    }

    /// The type of `local`, when it is one of those [`Self::mentioned`] has.
    fn mentioned_type(&self, local: LocalId) -> Option<TypeId> {
        let index = usize::try_from(local.0).ok()?;
        self.mentioned.get(index).copied().flatten()
    }

    /// Whether `local` may hold a value it is given later: a container, or a
    /// function. A bare value holds what it was assigned.
    fn is_holder(&self, local: LocalId) -> bool {
        self.mentioned_type(local)
            .is_some_and(|ty| !self.is_bare(ty))
    }

    /// Whether `ty` is a type parameter, or an optional one.
    fn is_bare(&self, ty: TypeId) -> bool {
        let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
        matches!(self.mir.types.get(payload), Some(Type::TypeParam { .. }))
    }

    /// The type parameter whose bare values are all the items of the list or set in
    /// `local`.
    fn bare_items(&self, local: LocalId) -> Option<Symbol> {
        let peeled = |ty| {
            let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
            self.mir.types.get(payload)
        };
        let (Type::List(item) | Type::Set(item)) = peeled(self.mentioned_type(local)?)? else {
            return None;
        };
        let Type::TypeParam { name } = peeled(*item)? else {
            return None;
        };
        Some(*name)
    }

    /// Record what `statement` passes.
    fn statement(&self, flow: &mut MissingFlow, statement: &Statement) {
        if let Some(value @ Rvalue::Closure { .. }) = statement.value() {
            // What it captures is in it, and is not what it is called with.
            self.closure(flow, value, statement.defs());
            return;
        }
        let mut read = Vec::new();
        statement.reads(|found| match found {
            Read::Operand(operand) => read_locals(operand, &mut read),
            Read::Base(local) => read.push(local),
        });
        if !matches!(statement.value(), Some(Rvalue::Use(_))) || statement.defs().is_none() {
            self.operates(flow, &read);
        }
        self.join(flow, &read, statement.defs(), statement.value());
    }

    /// Record that an operation does more with the locals `read` than hand them on.
    fn operates(&self, flow: &mut MissingFlow, read: &[LocalId]) {
        flow.operated
            .extend(read.iter().filter_map(|local| self.variable(*local)));
    }

    /// Record what `terminator` passes.
    fn terminator(&self, flow: &mut MissingFlow, terminator: &Terminator) {
        let made = called_operation(terminator);
        let mut read = Vec::new();
        terminator.reads(|operand| read_locals(operand, &mut read));
        if !matches!(terminator, Terminator::Return(_)) {
            self.operates(flow, &read);
        }
        self.join(flow, &read, terminator.defs(), made);
    }

    /// Record that `from` passes its value to `to`. Any type takes an erased value;
    /// one of a type parameter becomes one of another by a cast (`item as U`).
    fn pass(&self, flow: &mut MissingFlow, from: LocalId, to: LocalId, is_cast: bool) {
        let (Some(source), Some(target)) = (self.variable(from), self.variable(to)) else {
            return;
        };
        flow.pass(source, target);
        let ty_of = |local: LocalId| self.body.local_decl(local).map(|decl| decl.ty);
        let (Some(given), Some(taken)) = (ty_of(from), ty_of(to)) else {
            return;
        };
        if given == taken {
            return;
        }
        let steps = self.kinds.of_type(taken);
        for kind in self.kinds.of_type(given) {
            if is_cast || kind.is_none() {
                flow.ways.entry(kind).or_default().extend(&steps);
            }
        }
    }

    /// Record that `value`, or an operation that has none, reads the locals `read`
    /// and defines `dest`. What it defines may be one of the containers it read, or
    /// have one in it, as a new list or tuple has the lists it was made with.
    fn join(
        &self,
        flow: &mut MissingFlow,
        read: &[LocalId],
        dest: Option<LocalId>,
        value: Option<&Rvalue>,
    ) {
        let is_cast = matches!(value, Some(Rvalue::Use(_) | Rvalue::UnknownCast { .. }));
        let holders = read.iter().copied().filter(|local| self.is_holder(*local));
        for from in read {
            for to in holders.clone() {
                self.pass(flow, *from, to, false);
            }
            if let Some(to) = dest {
                self.pass(flow, *from, to, is_cast);
            }
        }
        let is_new = value
            .is_some_and(|made| matches!(made, Rvalue::Tuple(_)) || rvalue_mints_fresh_list(made));
        if let Some(from) = dest.filter(|local| self.is_holder(*local)) {
            for to in holders {
                match self.bare_items(to).filter(|_| is_new) {
                    Some(param) => flow.take(self.variable(from), self.variable(to), param),
                    None => self.pass(flow, from, to, false),
                }
            }
        }
    }

    /// Record what the closure `value` makes, held by `dest`, shares with this
    /// body: what it captures, what it is called with and what it answers.
    fn closure(&self, flow: &mut MissingFlow, value: &Rvalue, dest: Option<LocalId>) {
        let Rvalue::Closure { id, .. } = value else {
            return;
        };
        let Some(closure) = self.mir.closure(*id) else {
            return;
        };
        let inner = Walk::new(self.kinds, closure.as_mir_body());
        for capture in &closure.captures {
            let outside = self.variable(capture.source_local);
            let inside = capture.target_local.and_then(|local| inner.variable(local));
            if let (Some(source), Some(target)) = (outside, inside) {
                flow.pass(source, target);
                flow.pass(target, source);
            }
        }
        let Some(held) = dest.and_then(|local| self.variable(local)) else {
            return;
        };
        flow.made.push(held);
        for param in inner.body.params {
            if let Some(given) = inner.variable(*param) {
                flow.pass(held, given);
                // The caller has the very container it puts one in.
                if inner.is_holder(*param) {
                    flow.pass(given, held);
                    flow.lent.insert((given, held));
                }
            }
        }
        for operand in handed_out(inner.body.blocks) {
            let mut answered = Vec::new();
            read_locals(operand, &mut answered);
            for local in answered {
                let Some(answer) = inner.variable(local) else {
                    continue;
                };
                flow.pass(answer, held);
                if inner.is_holder(local) {
                    flow.answered.push((held, answer));
                }
            }
        }
    }
}

/// What a body of these `blocks` gives its caller: what it returns, and what it yields.
pub(crate) fn handed_out(blocks: &[BasicBlock]) -> impl Iterator<Item = &Operand> {
    blocks.iter().flat_map(|block| {
        let ends = block.terminator.as_ref().and_then(|end| {
            if let Terminator::Return(operand) = end {
                Some(operand)
            } else {
                called_operation(end).and_then(yielded)
            }
        });
        let runs = block.statements.iter().filter_map(Statement::value);
        runs.filter_map(yielded).chain(ends)
    })
}

/// The operation `terminator` runs, when it is one that may throw.
fn called_operation(terminator: &Terminator) -> Option<&Rvalue> {
    if let Terminator::Call {
        callee: Callee::Op(value, _),
        ..
    } = terminator
    {
        Some(value)
    } else {
        None
    }
}

/// What `value` gives the caller of the generator it is in.
const fn yielded(value: &Rvalue) -> Option<&Operand> {
    if let Rvalue::GeneratorYield { value: given, .. } = value {
        Some(given)
    } else {
        None
    }
}

/// Add the locals `operand` reads to `found`.
fn read_locals(operand: &Operand, found: &mut Vec<LocalId>) {
    if let Some(place) = operand.place() {
        place.read_locals(&mut |local| found.push(local));
    }
}
