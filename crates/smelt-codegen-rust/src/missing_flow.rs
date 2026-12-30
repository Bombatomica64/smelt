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

use std::collections::{HashMap, HashSet};

use smelt_hir::{Type, TypeId, TypeParamDef};
use smelt_mir::{
    BodyOwner, Callee, LocalId, Mir, MirBody, Operand, Read, Rvalue, Statement, Terminator,
    rvalue_mints_fresh_list,
};

use crate::{
    generic_bindings::visit_type_params,
    stored_params::{Kind, may_hold_function, stored_kinds},
};

/// A variable of one body of a function: its own, or a closure's.
pub(crate) type Variable = (BodyOwner, LocalId);

/// What the operations of one function pass between its variables.
#[derive(Debug, Default)]
pub(crate) struct MissingFlow {
    /// The variables each one passes its value to.
    passes: HashMap<Variable, Vec<Variable>>,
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
    /// Those that may hold one ([`Self::settle`]).
    own_functions: HashSet<Variable>,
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
    pub(crate) fn add_body(&mut self, mir: &Mir, body: MirBody<'_>) {
        let walk = Walk { mir, body };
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
        for made in std::mem::take(&mut self.made) {
            let held_by = self.walk([made], |variable| self.calling.contains(variable));
            for variable in held_by {
                self.pass(variable, made);
                self.own_functions.insert(variable);
            }
        }
        // The caller has the very container a function answers, and no function by it.
        for (held, container) in std::mem::take(&mut self.answered) {
            self.pass(held, container);
        }
    }

    /// Whether `variable` may hold a function made here.
    pub(crate) fn holds_own_function(&self, variable: &Variable) -> bool {
        self.own_functions.contains(variable)
    }

    /// The variables that `sources` reach `through` others, themselves included.
    pub(crate) fn reached_from(
        &self,
        sources: impl IntoIterator<Item = Variable>,
        through: Through,
    ) -> HashSet<Variable> {
        match through {
            Through::All => self.walk(sources, |_| true),
            Through::Holding => self.holding(sources),
        }
    }

    /// The variables that may hold a missing value `sources` do. Each is followed
    /// as one of its own type parameter, and of those it can become.
    fn holding(&self, sources: impl IntoIterator<Item = Variable>) -> HashSet<Variable> {
        let every: HashSet<Kind> = self.storing.values().flatten().copied().collect();
        let mut used_up = HashSet::new();
        let mut pending: Vec<(Variable, Kind)> = Vec::new();
        for source in sources {
            // An element read in place is used up in what is made of it
            // (`${items[i]}`), and is passed no further.
            if !self.calling.contains(&source) && !self.storing.contains_key(&source) {
                used_up.insert(source);
            }
            let of = if self.holds_own_function(&source) {
                Some(&every)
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
            for to in self.passes.get(&variable).into_iter().flatten() {
                pending.push((*to, kind));
                let becomes = self.ways.get(&kind).into_iter().flatten();
                pending.extend(becomes.map(|other| (*to, *other)));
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
    pub(crate) fn add_bounds(&mut self, mir: &Mir, declared: &[TypeParamDef]) {
        for param in declared {
            let own = Some(param.name);
            let bound = param.constraint.map(|ty| stored_kinds(mir, ty));
            for of in bound.into_iter().flatten().filter(Option::is_some) {
                self.ways.entry(own).or_default().insert(of);
                self.ways.entry(of).or_default().insert(own);
            }
        }
    }

    /// What a value given in one of `slots` may become in another by this function,
    /// where each is the type a slot has in it and the one it has for a caller.
    pub(crate) fn carried(&self, mir: &Mir, slots: &[(TypeId, TypeId)]) -> Vec<(Kind, Kind)> {
        let kinds: Vec<_> = slots
            .iter()
            .map(|(declared, here)| (stored_kinds(mir, *declared), stored_kinds(mir, *here)))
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
            grows |= from != to && self.ways.entry(from).or_default().insert(to);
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
                    if *other != kind && found.insert(*other) {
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
        keep: impl Fn(&Variable) -> bool,
    ) -> HashSet<Variable> {
        let mut pending: Vec<Variable> = sources.into_iter().collect();
        let mut reached = HashSet::new();
        while let Some(variable) = pending.pop() {
            if keep(&variable) && reached.insert(variable) {
                pending.extend(self.passes.get(&variable).into_iter().flatten().copied());
            }
        }
        reached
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
    /// The body.
    body: MirBody<'mir>,
}

impl Walk<'_> {
    /// Record what the types of the body's locals say of them.
    fn variables(&self, flow: &mut MissingFlow) {
        for index in 0..self.body.locals.len() {
            let Ok(local) = u32::try_from(index).map(LocalId) else {
                continue;
            };
            let Some(ty) = self.mentioned_type(local) else {
                continue;
            };
            let stored = stored_kinds(self.mir, ty);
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

    /// The type of `local`, when it mentions a type parameter or can hold a
    /// function that takes one, as an erased value can.
    fn mentioned_type(&self, local: LocalId) -> Option<TypeId> {
        self.body
            .local_decl(local)
            .map(|decl| decl.ty)
            .filter(|ty| {
                visit_type_params(self.mir, *ty, &mut |_| true) || may_hold_function(self.mir, *ty)
            })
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

    /// Whether a new container made from what `local` holds can share a container
    /// with it. From a `T[]` it only takes values of `T`, which nothing is put in.
    fn shares_parts(&self, local: LocalId) -> bool {
        let Some(ty) = self.mentioned_type(local) else {
            return false;
        };
        let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
        !matches!(self.mir.types.get(payload),
            Some(Type::List(item) | Type::Set(item)) if self.is_bare(*item))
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
        self.join(flow, &read, statement.defs(), statement.value());
    }

    /// Record what `terminator` passes.
    fn terminator(&self, flow: &mut MissingFlow, terminator: &Terminator) {
        let value = match terminator {
            Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            } => Some(value),
            _ => None,
        };
        let mut read = Vec::new();
        terminator.reads(|operand| read_locals(operand, &mut read));
        self.join(flow, &read, terminator.defs(), value.map(AsRef::as_ref));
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
        let steps = stored_kinds(self.mir, taken);
        for kind in stored_kinds(self.mir, given) {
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
            for to in holders.filter(|local| !is_new || self.shares_parts(*local)) {
                self.pass(flow, from, to, false);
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
        let inner = Walk {
            mir: self.mir,
            body: closure.as_mir_body(),
        };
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
            }
        }
        for block in inner.body.blocks {
            if let Some(Terminator::Return(operand)) = &block.terminator {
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
}

/// Add the locals `operand` reads to `found`.
fn read_locals(operand: &Operand, found: &mut Vec<LocalId>) {
    if let Some(place) = operand.place() {
        place.read_locals(&mut |local| found.push(local));
    }
}
