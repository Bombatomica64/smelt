//! Values of a type parameter that may be missing.
//!
//! `const last = items[i]` with `items: T[]` is typed `T`, yet JavaScript
//! answers `undefined` when `i` is past the end. A typed list has no such `T`
//! to give and reads its element type's default, while an erased list reads
//! `undefined`. What a typed read past the end should be is undecided
//! (`docs/null-and-undefined.md`, "Open"), so a rule that makes a function
//! generic asks here first and leaves such a function as it was.
//!
//! A missing value follows the value wherever it goes: into a record, a list, a
//! closure's result, a caller. So the variables it reaches are asked for, in the
//! function, the closures it creates and, by what each callee leaves in its result
//! and its parameters, across calls ([`crate::missing_flow`]). The makers are an
//! element read that may not find its value, an optional value (a key read's,
//! `items.pop()`) put where its absence cannot be kept with no presence test
//! proving it is there ([`smelt_mir::narrowing`]), a variable declared without a
//! value that some path reads as it is, an operation that sets the
//! length of a list or deletes a slot, and a call of a function whose body is not
//! known here. A write past the end of a list fills the slots before it with the
//! element type's default (`docs/null-and-undefined.md`), so it makes one only
//! for a question about the text ([`Question`]).
//!
//! Only a value that is of the parameter itself, or may be, is asked for
//! ([`may_be_of_param`]): any other type is the same with the parameter erased,
//! so erasing it would tell nothing more.
//!
//! A read is known to find its element when it opens the block entered only by
//! the true edge of `i < items.length`: what `for (const item of items)` and a
//! counted loop lower to. Any other read may miss, which costs a function its
//! type parameter and never a wrong answer.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the rule is shared with the lifting"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    BinOp, IntWidth, Symbol, Type, TypeArgumentValue, TypeArguments, TypeId, UnresolvedTypeArgument,
};
use smelt_mir::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, FuncId, LocalDecl, LocalId, LocalKind, Mir,
    MirBody, MirClosure, MirFunction, NegativeIndex, Operand, Place, Rvalue, Statement, Terminator,
    narrowing::AssertedOptionals,
};

use crate::{
    classify::SlotOwner,
    generic_bindings::{bare_type_param, visit_type_params},
    id_index,
    missing_flow::{LeftBy, MissingFlow, Through, Variable, handed_out},
    stored_params::StoredKinds,
    type_param_uses::UseReason,
};

/// The functions of a program that may hand a missing value to their caller,
/// in their result or in a container they were given.
#[derive(Debug)]
pub(crate) struct MissingElements {
    /// The variables that may hold one, of each such function: it makes one, or
    /// calls a function that does.
    variables: Reached,
    /// The same with those that may hold a slot a write past the end of a list
    /// filled ([`Question::Text`]).
    with_filled: Reached,
    /// The functions that ask something of a value of a type parameter they are
    /// given: one that only stores it, or hands it back, asks nothing.
    asking: HashSet<FuncId>,
    /// The variables of each function that a function it calls left one of its own in.
    received: Reached,
    /// The functions of them that leave an empty slot in a list by its length
    /// (`items.length = n`, `new Array<T>(n)`, `delete items[i]`), directly or
    /// through one they call.
    gappers: HashSet<FuncId>,
    /// Each element type a list or dictionary may be read or left empty at,
    /// with the function that does.
    unfound: Vec<(FuncId, TypeId)>,
}

impl MissingElements {
    /// Find them, to a fixpoint over the calls between functions.
    pub(crate) fn of(mir: &Mir, asserted: &AssertedOptionals) -> Self {
        let kinds = StoredKinds::of(mir);
        let mut searched: Vec<(FuncId, Search<'_>)> = mir
            .functions
            .iter()
            .map(|function| (function.id, Search::of(&kinds, asserted, function)))
            .collect();
        carry_calls(&kinds, &mut searched);
        Self {
            variables: reached_in(mir, &searched, Question::Presence),
            with_filled: reached_in(mir, &searched, Question::Text),
            asking: asking(mir),
            received: searched
                .iter()
                .map(|(id, search)| (*id, search.flow.received().clone()))
                .collect(),
            gappers: called_by(&searched, |search| search.leaves_gap),
            unfound: searched
                .iter()
                .flat_map(|(id, search)| search.unfound.iter().map(|ty| (*id, *ty)))
                .collect(),
        }
    }

    /// Whether `function` may hold a missing value of a type parameter, any of
    /// them: a function that keeps one parameter for its text types the others.
    pub(crate) fn held_by(&self, function: &MirFunction) -> HeldMissing<'_> {
        HeldMissing {
            everywhere: false,
            asking: Some(&self.asking),
            received: self.received.get(&function.id),
            variables: self.variables.get(&function.id),
            with_filled: self.with_filled.get(&function.id),
            gap: self.gappers.contains(&function.id),
        }
    }

    /// The element types of which a missing value may be needed, each with the
    /// function that needs it.
    pub(crate) fn unfound(&self) -> &[(FuncId, TypeId)] {
        &self.unfound
    }
}

/// What is asked of a value of a type parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    /// Whether it is there, or what kind of value it is. A slot that a write past
    /// the end of a list filled answers as the default it holds
    /// (`docs/null-and-undefined.md`).
    Presence,
    /// Its text, which is `undefined` for such a slot too.
    Text,
}

/// The missing values of a type parameter a function may hold.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HeldMissing<'held> {
    /// Whether every value of a parameter is taken for a missing one.
    pub(crate) everywhere: bool,
    /// The functions that ask something of a value of a type parameter they are
    /// given.
    asking: Option<&'held HashSet<FuncId>>,
    /// The variables that a function called left one of its own in.
    received: Option<&'held HashSet<Variable>>,
    /// The variables that may hold one; `None` when no operation makes one.
    variables: Option<&'held HashSet<Variable>>,
    /// The same with those that may hold a filled slot.
    with_filled: Option<&'held HashSet<Variable>>,
    /// Whether it may hold an empty slot of a list whose length was set, which
    /// is there to be read as `undefined`.
    pub(crate) gap: bool,
}

impl HeldMissing<'_> {
    /// Whether the function `callee` may ask something of a value it is given.
    pub(crate) fn is_asked_by(self, callee: FuncId) -> bool {
        self.asking.is_none_or(|asking| asking.contains(&callee))
    }

    /// Whether the call that answers `variable` may have made a function that is in it.
    pub(crate) fn is_received(self, variable: Variable) -> bool {
        self.everywhere || self.received.is_some_and(|held| held.contains(&variable))
    }

    /// Whether what `operand` reads in the body `owner` may be a missing value,
    /// as far as `asked` is concerned. An element read in place may, whatever
    /// its list holds.
    pub(crate) fn reaches(self, owner: BodyOwner, operand: &Operand, asked: Question) -> bool {
        if self.everywhere {
            return operand.place().is_some();
        }
        let held = match asked {
            Question::Presence => self.variables,
            Question::Text => self.with_filled,
        };
        held.is_some_and(|variables| match operand.place() {
            Some(Place::Index { .. }) => true,
            Some(Place::Local(local) | Place::Field { base: local, .. }) => {
                variables.contains(&(owner, *local))
            }
            Some(Place::Global { .. }) | None => false,
        })
    }
}

/// Whether a value of type `ty` is one of a type parameter, or may be: `T`,
/// `T | undefined`, `T | boolean`.
///
/// Only such a value can be told missing when the parameter is erased: it is the
/// erased carrier then, which holds `undefined`. A `T[]`, or a `Box<T> | string`,
/// is the same list and the same enum with the parameter erased, and a read past
/// the end gives their default either way.
pub(crate) fn may_be_of_param(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::TypeParam { name }) => !name.is_own_param(),
        Some(Type::Optional(payload, _)) => may_be_of_param(mir, *payload),
        Some(Type::Union(arms)) => arms.iter().any(|arm| may_be_of_param(mir, *arm)),
        _ => false,
    }
}

/// The type of what a body that returns a `return_ty` hands out: a `T` for a
/// `Promise<T>` and for a generator of them.
fn answered_type(mir: &Mir, return_ty: TypeId) -> TypeId {
    match mir.types.get(return_ty) {
        Some(Type::Future(answer)) => *answer,
        Some(Type::Generator { yield_ty, .. }) => *yield_ty,
        _ => return_ty,
    }
}

/// The functions of `mir` with a use that a missing value of one of the type
/// parameters they are given would not answer, to a fixpoint over the calls
/// between functions: one that hands the value to such a function is another.
fn asking(mir: &Mir) -> HashSet<FuncId> {
    let mut found = HashSet::new();
    loop {
        let more: Vec<FuncId> = mir
            .functions
            .iter()
            .filter(|function| !found.contains(&function.id) && asks(mir, function, &found))
            .map(|function| function.id)
            .collect();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

/// Whether `function` asks something of a value of a type parameter it is given,
/// itself or by a call of one of the functions `asking`. It is given one too by a call
/// of a function it answers (`(item: T) => void`).
fn asks(mir: &Mir, function: &MirFunction, asking: &HashSet<FuncId>) -> bool {
    let mut params = HashSet::new();
    let given = function.params.iter().filter_map(|param| {
        let decl = function.locals.get(param.index())?;
        Some(decl.ty)
    });
    for ty in given.chain([function.return_ty]) {
        visit_type_params(mir, ty, &mut |name| {
            params.insert(name);
            false
        });
    }
    let missing = || HeldMissing {
        everywhere: true,
        asking: Some(asking),
        received: None,
        variables: None,
        with_filled: None,
        gap: false,
    };
    // A slot filled from another type reads no value the function was given.
    params.into_iter().any(|name| {
        crate::type_param_uses::inspections(mir, function, name, &missing)
            .iter()
            .any(|used| used.reason != UseReason::FilledFromAnotherType)
    })
}

/// Where a function leaves a missing value for its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// In what it returns.
    Result,
    /// In the container given as the parameter at this position, or in what it
    /// calls a function given there with.
    Param(usize),
}

/// Variables of each function.
type Reached = HashMap<FuncId, HashSet<Variable>>;

/// The variables of each function that may hold a missing value, to a fixpoint
/// over the calls between functions, as far as `asked` is concerned. A function
/// without any is not named.
fn reached_in(mir: &Mir, searched: &[(FuncId, Search<'_>)], asked: Question) -> Reached {
    let called = settle_reached(mir, searched, asked, None);
    settle_reached(mir, searched, asked, Some(&called))
}

/// [`reached_in`] where `called` names the parameters through which a function may
/// call one it was given with a missing value; without it, those very parameters,
/// among all that the missing values pass through.
fn settle_reached(
    mir: &Mir,
    searched: &[(FuncId, Search<'_>)],
    asked: Question,
    called: Option<&Reached>,
) -> Reached {
    let through = called.map_or(Through::All, |_| Through::Holding);
    let by_id: HashMap<FuncId, &Search<'_>> =
        searched.iter().map(|(id, search)| (*id, search)).collect();
    let mut found = Reached::new();
    let mut visits = Visits::of(searched, |search| {
        search
            .left_by
            .iter()
            .map(|(callee, _, _)| *callee)
            .collect()
    });
    while visits.are_due() {
        for (at, (id, search)) in searched.iter().enumerate() {
            if !visits.take(at) {
                continue;
            }
            let reached = search.reached(asked, through, |callee, part, given| {
                let is_in = |within: &Reached, variable: &Variable| {
                    within
                        .get(&callee)
                        .is_some_and(|variables| variables.contains(variable))
                };
                let holds = |variable: &Variable| is_in(&found, variable);
                match part {
                    Part::Result => by_id.get(&callee).is_some_and(|function| {
                        function.returns_missing || function.returned.iter().any(holds)
                    }),
                    Part::Param(position) => mir
                        .function(callee)
                        .and_then(|function| function.params.get(position))
                        .is_some_and(|param| {
                            let received = (BodyOwner::Function(callee), *param);
                            holds(&received)
                                || (search.flow.holds_own_function(given)
                                    && called.is_some_and(|within| is_in(within, &received)))
                        }),
                }
            });
            if found.get(id).map_or(0, HashSet::len) < reached.len() {
                found.insert(*id, reached);
                visits.changed(*id);
            }
        }
    }
    found
}

/// Give each function what the functions it calls do to its values: the ways a
/// missing one of a type parameter becomes one of another there, and the functions
/// made there that are left here.
///
/// To a fixpoint over the calls, which ends whatever types the calls are made at. A way
/// is a pair of type parameters the program names or of the erased kind, whatever
/// is made of them (`T[]` is of `T`), and a function is left in a variable: there are
/// finitely many of both, each round but the last adds one, and none is taken back.
fn carry_calls(kinds: &StoredKinds<'_>, searched: &mut [(FuncId, Search<'_>)]) {
    let position: HashMap<FuncId, usize> = searched
        .iter()
        .enumerate()
        .map(|(at, (id, _))| (*id, at))
        .collect();
    let mut visits = Visits::of(searched, |search| {
        search.converting.iter().map(|call| call.callee).collect()
    });
    while visits.are_due() {
        for at in 0..searched.len() {
            let Some((_, caller)) = searched.get(at).filter(|_| visits.take(at)) else {
                continue;
            };
            let mut steps = Vec::new();
            let mut left = Vec::new();
            for call in &caller.converting {
                let known = position.get(&call.callee);
                if let Some((_, callee)) = known.and_then(|index| searched.get(*index)) {
                    steps.extend(callee.flow.carried(kinds, &call.slots));
                    let parts = call.parts.iter().copied();
                    left.extend(parts.filter(|(part, _)| callee.leaves_function(*part)));
                }
            }
            if let Some((id, own)) = searched.get_mut(at) {
                let mut grows = own.flow.add_ways(steps);
                for (_, variable) in left {
                    grows |= own.flow.receive(variable);
                }
                if grows {
                    visits.changed(*id);
                }
            }
        }
    }
}

/// Which searched functions a fixpoint over the calls has still to visit: each once,
/// and again whenever one it calls has changed since. The others would find what they
/// found before.
struct Visits {
    /// The positions of the functions that call each one.
    callers: HashMap<FuncId, Vec<usize>>,
    /// Whether the function at each position is to be visited.
    due: Vec<bool>,
}

impl Visits {
    /// All of `searched`, where `depends_on` names the functions one depends on.
    fn of(
        searched: &[(FuncId, Search<'_>)],
        depends_on: impl Fn(&Search<'_>) -> HashSet<FuncId>,
    ) -> Self {
        let mut callers: HashMap<FuncId, Vec<usize>> = HashMap::new();
        for (at, (_, search)) in searched.iter().enumerate() {
            for callee in depends_on(search) {
                callers.entry(callee).or_default().push(at);
            }
        }
        Self {
            callers,
            due: vec![true; searched.len()],
        }
    }

    /// Whether any is left.
    fn are_due(&self) -> bool {
        self.due.contains(&true)
    }

    /// Whether the one at position `at` is to be visited, which it now is.
    fn take(&mut self, at: usize) -> bool {
        self.due.get_mut(at).is_some_and(std::mem::take)
    }

    /// Have those that call `callee` visited again.
    fn changed(&mut self, callee: FuncId) {
        for at in self.callers.get(&callee).into_iter().flatten() {
            if let Some(due) = self.due.get_mut(*at) {
                *due = true;
            }
        }
    }
}

/// The searched functions that `does` holds of, and those that call one, to a
/// fixpoint over the calls between functions.
fn called_by(
    searched: &[(FuncId, Search<'_>)],
    does: impl Fn(&Search<'_>) -> bool,
) -> HashSet<FuncId> {
    let mut found: HashSet<FuncId> = HashSet::new();
    loop {
        let known = found.len();
        for (id, search) in searched {
            if does(search) || search.calls.iter().any(|callee| found.contains(callee)) {
                found.insert(*id);
            }
        }
        if found.len() == known {
            return found;
        }
    }
}

/// A call of a function known here.
struct Converting {
    /// The function.
    callee: FuncId,
    /// Of each argument and of the answer, the type the function declares and the one
    /// it has here.
    slots: Vec<(TypeId, TypeId)>,
    /// The variables given and answered.
    parts: Vec<(Part, Variable)>,
}

/// What one function, with the closures it creates, does that may leave it
/// with a missing value.
struct Search<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// What the values of each type are of.
    kinds: &'mir StoredKinds<'mir>,
    /// The optional locals read as present with no test proving it.
    asserted: &'mir AssertedOptionals,
    /// Whether it leaves an empty slot in a list by its length.
    leaves_gap: bool,
    /// The functions whose missing value would reach it.
    calls: HashSet<FuncId>,
    /// The element types it needs a missing value of.
    unfound: HashSet<TypeId>,
    /// The closures already searched.
    seen: HashSet<u32>,
    /// The variables an operation leaves a missing value in.
    left_in: Vec<Variable>,
    /// The variables a function not known here leaves a missing value in. One made in a
    /// function called may be among those functions: what it leaves of its own is in the
    /// variable it is called through as well, and is followed from there.
    left_by_given: Vec<Variable>,
    /// The lists a write may have filled slots of.
    filled: Vec<Variable>,
    /// The variables a call of each function leaves a missing value in, when
    /// that function leaves one in the part of it named.
    left_by: Vec<(FuncId, Part, Variable)>,
    /// The calls of functions known here.
    converting: Vec<Converting>,
    /// The parameters.
    params: Vec<Variable>,
    /// The variables the function returns.
    returned: Vec<Variable>,
    /// Whether it returns an element as it reads it, or loses an absence in
    /// what it returns.
    returns_missing: bool,
    /// What the operations pass between the variables.
    flow: MissingFlow,
}

impl<'mir> Search<'mir> {
    /// Search `function`.
    fn of(
        kinds: &'mir StoredKinds<'mir>,
        asserted: &'mir AssertedOptionals,
        function: &MirFunction,
    ) -> Self {
        let mir = kinds.mir;
        let body = function.as_mir_body();
        let mut search = Self {
            mir,
            kinds,
            asserted,
            leaves_gap: false,
            calls: HashSet::new(),
            unfound: HashSet::new(),
            seen: HashSet::new(),
            left_in: Vec::new(),
            left_by_given: Vec::new(),
            filled: Vec::new(),
            left_by: Vec::new(),
            converting: Vec::new(),
            params: body
                .params
                .iter()
                .map(|param| (body.owner, *param))
                .collect(),
            returned: Vec::new(),
            returns_missing: false,
            flow: MissingFlow::default(),
        };
        search.flow.add_bounds(kinds, &function.type_params);
        if let Some(class) = mir.classes.iter().find(|class| {
            let mut own = class.methods.iter().chain(&class.static_methods);
            class.constructor == Some(function.id) || own.any(|id| *id == function.id)
        }) {
            search.flow.add_bounds(kinds, &class.type_params);
        }
        search.body(body, function.return_ty, &HashSet::new());
        for operand in handed_out(body.blocks) {
            let base = crate::type_param_uses::base_local(operand);
            search
                .returned
                .extend(base.map(|local| (body.owner, local)));
        }
        search.returns_missing |= search.returns_absence(body, function.return_ty);
        search.returns_missing |= search.returns_element(function.return_ty, body.blocks);
        search.flow.settle();
        search
    }

    /// The variables that may hold a missing value, when the callees leave one in
    /// the parts `leaves` says, as far as `asked` is concerned.
    fn reached(
        &self,
        asked: Question,
        through: Through,
        leaves: impl Fn(FuncId, Part, &Variable) -> bool,
    ) -> HashSet<Variable> {
        let filled: &[Variable] = match asked {
            Question::Presence => &[],
            Question::Text => &self.filled,
        };
        let given = self
            .left_by
            .iter()
            .filter(|(callee, part, variable)| leaves(*callee, *part, variable))
            .map(|(_, _, variable)| *variable);
        let sources = self.left_in.iter().chain(filled).copied().chain(given);
        let mut found = self.flow.reached_from(sources, LeftBy::Program, through);
        let outside = self.left_by_given.iter().copied();
        found.extend(self.flow.reached_from(outside, LeftBy::Given, through));
        found
    }

    /// Whether a function made here may be in `part` of a call of this one.
    fn leaves_function(&self, part: Part) -> bool {
        let mut left = match part {
            Part::Result => self.returned.iter(),
            Part::Param(at) => self.params.get(at..=at).unwrap_or_default().iter(),
        };
        left.any(|variable| self.flow.holds_own_function(variable))
    }

    /// Record that a missing value is left in `local` of `body` when `made`.
    fn leave(&mut self, body: MirBody<'_>, local: LocalId, made: bool) {
        if made {
            self.left_in.push((body.owner, local));
        }
    }

    /// Search one body, whose locals `captured` hold closures the function creates.
    fn body(&mut self, body: MirBody<'_>, return_ty: TypeId, captured: &HashSet<LocalId>) {
        self.flow.add_body(self.kinds, body);
        // One lost on its way into a container is found with the container
        // ([`Self::rvalue`]), and one lost on its way out is in no variable.
        let mut lost_in = Vec::new();
        crate::classify::for_each_operand_flow(
            self.mir,
            (body.locals, body.blocks),
            return_ty,
            true,
            |operand, slot, owner| {
                // A callee is instantiated at the optional type itself, and a
                // record's field is judged at the record's own type arguments
                // ([`Self::field_loses_absence`]).
                let instantiated = owner.is_declaration()
                    && matches!(self.mir.types.get(slot), Some(Type::TypeParam { .. }));
                let proven = matches!(owner, SlotOwner::Local(_))
                    && self.proven_present(body, operand, slot);
                if !instantiated
                    && !proven
                    && let SlotOwner::Local(local) = owner
                    && self.loses_absence(body, operand, slot)
                {
                    lost_in.push((body.owner, local));
                }
                // A function made here has the type parameters of this one.
                if instantiated
                    && let Some(local) = self.absence_given_at(body, operand)
                    && self.payload(body, local) == Some(slot)
                {
                    lost_in.push((body.owner, local));
                }
            },
        );
        self.left_in.extend(lost_in);
        let own = own_closures(body, captured);
        for block in body.blocks {
            let guard = entering_guard(self.mir, body.locals, body.blocks, block.id);
            let mut opens_block = true;
            for statement in &block.statements {
                if let Statement::StorageLive(_) = statement {
                    continue;
                }
                if !(opens_block && guard.is_some() && guard == guarded_read(statement)) {
                    statement.reads(|read| {
                        if let smelt_mir::Read::Operand(operand) = read {
                            self.operand(body, operand, stored_in(statement));
                        }
                    });
                }
                opens_block = false;
                self.statement(body, statement, &own);
            }
            if let Some(terminator) = &block.terminator {
                terminator.reads(|operand| self.operand(body, operand, terminator.defs()));
                self.terminator(body, terminator, &own);
            }
        }
    }

    /// Whether `ty` mentions a type parameter.
    fn mentions(&self, ty: TypeId) -> bool {
        visit_type_params(self.mir, ty, &mut |_| true)
    }

    /// Whether the type of `local` mentions one.
    fn local_mentions(&self, body: MirBody<'_>, local: LocalId) -> bool {
        body.local_decl(local)
            .is_some_and(|decl| self.mentions(decl.ty))
    }

    /// Whether `operand` is an optional value and `slot` holds none, so an
    /// absent one is lost there. An erased slot keeps it as `undefined`.
    fn loses_absence(&self, body: MirBody<'_>, operand: &Operand, slot: TypeId) -> bool {
        let optional = |ty: TypeId| matches!(self.mir.types.get(ty), Some(Type::Optional(..)));
        crate::generic_inspection::inspected_type(self.mir, body.locals, operand)
            .is_some_and(|ty| optional(ty) && self.mentions(ty))
            && !optional(slot)
            && may_be_of_param(self.mir, slot)
    }

    /// The type of what `local` holds where it is there.
    fn payload(&self, body: MirBody<'_>, local: LocalId) -> Option<TypeId> {
        let ty = body.local_decl(local)?.ty;
        Some(smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0)
    }

    /// The optional variable of a type parameter that `operand`, an argument, is.
    fn absence_given_at(&self, body: MirBody<'_>, operand: &Operand) -> Option<LocalId> {
        let local = whole_local(operand)?;
        let ty = body.local_decl(local)?.ty;
        let is_optional = matches!(self.mir.types.get(ty), Some(Type::Optional(..)));
        (is_optional && may_be_of_param(self.mir, ty)).then_some(local)
    }

    /// The optional variables of `args` that `callee` takes as a value of a type
    /// parameter it has at a type with no absent value: `asked(found)` is
    /// `asked<T>`, whatever the variable admits, and one absent is lost there.
    fn given_as_present(
        &self,
        body: MirBody<'_>,
        (callee, stated): (FuncId, &TypeArguments),
        args: &[Operand],
    ) -> Vec<Variable> {
        let Some(function) = self.mir.function(callee) else {
            return Vec::new();
        };
        let takes_absence = |param: LocalId| {
            let declared = function.as_mir_body().local_decl(param);
            match declared.and_then(|decl| self.mir.types.get(decl.ty)) {
                Some(Type::TypeParam { name }) => match stated.of(*name) {
                    Some(TypeArgumentValue::Resolved(at)) => matches!(
                        self.mir.types.get(at),
                        Some(Type::Optional(..) | Type::Unknown)
                    ),
                    // A type with no spelling is one that a test before the call
                    // narrowed (`T & object`), which found the value there.
                    Some(TypeArgumentValue::Unresolved(why)) => {
                        why == UnresolvedTypeArgument::NotSpelled
                    }
                    None => false,
                },
                _ => true,
            }
        };
        let given = function.params.iter().zip(args);
        given
            .filter(|(param, _)| !takes_absence(**param))
            .filter_map(|(_, operand)| self.absence_given_at(body, operand))
            .map(|local| (body.owner, local))
            .collect()
    }

    /// Whether `operand`, assigned to a local of type `slot`, is an optional read
    /// at its payload type after a presence test, as every such read of it is.
    fn proven_present(&self, body: MirBody<'_>, operand: &Operand, slot: TypeId) -> bool {
        whole_local(operand).is_some_and(|local| {
            let held = body
                .local_decl(local)
                .and_then(|decl| self.mir.types.get(decl.ty));
            matches!(held, Some(Type::Optional(payload, _))
                if smelt_hir::type_normalize::peel_optional(&self.mir.types, *payload).0 == slot)
                && !self.asserted.contains(body.owner, local)
        })
    }

    /// Whether `value`, evaluated into `dest`, stores an optional value in a
    /// container that keeps no absent one.
    fn stores_absence(&self, body: MirBody<'_>, value: &Rvalue, dest: LocalId) -> bool {
        let mut containers = vec![dest];
        value.reads(|operand| containers.extend(operand.local()));
        let held: Vec<TypeId> = containers
            .into_iter()
            .filter_map(|local| self.held_type(body, local))
            .collect();
        smelt_mir::list_escape::rvalue_stored_operands(value)
            .into_iter()
            .any(|operand| {
                held.iter()
                    .any(|slot| self.loses_absence(body, operand, *slot))
            })
    }

    /// Whether a property of the record `base` is given an optional value it
    /// does not keep the absence of.
    fn field_loses_absence(
        &self,
        body: MirBody<'_>,
        base: LocalId,
        field: Symbol,
        operand: &Operand,
    ) -> bool {
        let place = Operand::Copy(Place::Field { base, field });
        crate::generic_inspection::inspected_type(self.mir, body.locals, &place)
            .is_some_and(|slot| self.loses_absence(body, operand, slot))
    }

    /// [`Self::field_loses_absence`] for every property of the record literal
    /// `value`, built as `dest`.
    fn literal_loses_absence(&self, body: MirBody<'_>, value: &Rvalue, dest: LocalId) -> bool {
        if let Rvalue::Struct { fields, .. } = value {
            return fields
                .iter()
                .any(|(field, operand)| self.field_loses_absence(body, dest, *field, operand));
        }
        let (Rvalue::Dict(entries), Some(Type::Class { name, .. })) = (
            value,
            body.local_decl(dest)
                .and_then(|decl| self.mir.types.get(decl.ty)),
        ) else {
            return false;
        };
        let declared = crate::classify::record_properties(self.mir, *name);
        entries.iter().any(|(key, operand)| {
            let Operand::Const(Constant::String(property)) = key else {
                return false;
            };
            declared
                .get(property.as_str())
                .is_some_and(|field| self.field_loses_absence(body, dest, field.name, operand))
        })
    }

    /// The type of what the container `local` holds.
    fn held_type(&self, body: MirBody<'_>, local: LocalId) -> Option<TypeId> {
        if let Type::List(held) | Type::Set(held) | Type::Dict(_, held) | Type::JsMap(_, held) =
            self.mir.types.get(body.local_decl(local)?.ty)?
        {
            Some(*held)
        } else {
            None
        }
    }

    /// A read of a list element or a dictionary key that may not be there, by an
    /// operation that defines `dest`.
    fn operand(&mut self, body: MirBody<'_>, operand: &Operand, dest: Option<LocalId>) {
        let base = match operand.place() {
            Some(
                Place::Field { base, .. }
                | Place::Index {
                    base,
                    negative: NegativeIndex::OutOfRange,
                    ..
                },
            ) => *base,
            // Python's read raises past the end, so it always finds its element.
            Some(Place::Index { .. } | Place::Local(_) | Place::Global { .. }) | None => return,
        };
        let made = self
            .held_type(body, base)
            .is_some_and(|held| may_be_of_param(self.mir, held));
        // An optional variable keeps the absence.
        let keeps = |local: LocalId| {
            body.local_decl(local)
                .is_some_and(|decl| matches!(self.mir.types.get(decl.ty), Some(Type::Optional(..))))
        };
        if let Some(local) = dest.filter(|local| made && !keeps(*local)) {
            self.left_in.push((body.owner, local));
        }
        self.may_leave_unfound(body, base);
    }

    /// Record that an element of the container `local` holds, or of each one its
    /// union does, may not be there.
    fn may_leave_unfound(&mut self, body: MirBody<'_>, local: LocalId) {
        let Some(decl) = body.local_decl(local) else {
            return;
        };
        let held = |ty: TypeId| match self.mir.types.get(ty) {
            Some(Type::List(held) | Type::Dict(_, held) | Type::JsMap(_, held)) => Some(*held),
            _ => None,
        };
        match self.mir.types.get(decl.ty) {
            Some(Type::Union(arms)) => {
                self.unfound
                    .extend(arms.iter().filter_map(|arm| held(*arm)));
            }
            _ => self.unfound.extend(held(decl.ty)),
        }
    }

    /// What `statement` does beyond its reads.
    fn statement(&mut self, body: MirBody<'_>, statement: &Statement, own: &HashSet<LocalId>) {
        match statement {
            Statement::Assign { dest, value } => {
                self.leave(body, *dest, self.starts_unset(body, *dest, value));
                self.rvalue(body, value, *dest, own);
            }
            Statement::AssignPlace { place, value } => {
                let (Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. }) =
                    place
                else {
                    return;
                };
                // A write past the end, or of the length, leaves a gap.
                if !matches!(place, Place::Local(_)) {
                    self.may_leave_unfound(body, *base);
                }
                let fills = matches!(place, Place::Index { .. })
                    && body.local_decl(*base).is_some_and(|decl| {
                        matches!(self.mir.types.get(decl.ty), Some(Type::List(held))
                            if may_be_of_param(self.mir, *held))
                    });
                self.filled.extend(fills.then_some((body.owner, *base)));
                self.rvalue(body, value, *base, own);
                // What a local takes is a flow [`Self::body`] has judged.
                if let Rvalue::Use(operand) = value
                    && !matches!(place, Place::Local(_))
                {
                    let loses = self
                        .held_type(body, *base)
                        .is_some_and(|ty| self.loses_absence(body, operand, ty))
                        || matches!(place, Place::Field { base: record, field }
                            if self.field_loses_absence(body, *record, *field, operand));
                    self.leave(body, *base, loses);
                }
            }
            Statement::DictEntryUpdate { base, value, .. } => {
                self.rvalue(body, value, *base, own);
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// Whether `value`, stored in `dest`, is the `undefined` a variable of the
    /// source holds until it is assigned (`let last: T;`). Lowering stores none
    /// where every path assigns the variable before reading it.
    fn starts_unset(&self, body: MirBody<'_>, dest: LocalId, value: &Rvalue) -> bool {
        matches!(value, Rvalue::Use(Operand::Const(Constant::Undefined)))
            && body.local_decl(dest).is_some_and(|decl| {
                matches!(decl.kind, LocalKind::UserBinding(_))
                    && !matches!(self.mir.types.get(decl.ty), Some(Type::Optional(..)))
                    && may_be_of_param(self.mir, decl.ty)
            })
    }

    /// What evaluating `value` into `dest` does beyond its reads.
    fn rvalue(&mut self, body: MirBody<'_>, value: &Rvalue, dest: LocalId, own: &HashSet<LocalId>) {
        if let Rvalue::Closure { id, .. } = value
            && self.seen.insert(id.0)
            && let Some(closure) = self.mir.closure(*id)
        {
            self.body(
                closure.as_mir_body(),
                closure.return_ty,
                &captured_closures(closure, own),
            );
            // An element returned in place is in no variable of the closure: a
            // call of the closure answers it. So it does one that is absent in an
            // optional variable no test looked at.
            if self.returns_element(closure.return_ty, &closure.blocks)
                || self.returns_absence(closure.as_mir_body(), closure.return_ty)
            {
                self.left_in.push((body.owner, dest));
            }
        }
        let called = smelt_mir::list_escape::rvalue_called_operands(value);
        // No program shows today that a method called on a union, or on an object of a
        // bound, is of the program and not given to it: what such a call is given is
        // converted to its arms, which costs its type parameter by itself
        // ([`UseReason::Inspected`]). A rule that types those arguments relies on this.
        let runs_a_method = matches!(
            value,
            Rvalue::UnionMethod { .. }
                | Rvalue::BoundMethod { .. }
                | Rvalue::BoundField { .. }
                | Rvalue::ExternalClassInstance { .. }
                | Rvalue::GeneratorYield { .. }
        );
        let is_unknown = |operand: &&Operand| self.unknown_function(body, operand, own);
        if runs_a_method || called.iter().any(is_unknown) {
            // The function called is not given to itself.
            let mut given = Vec::new();
            value.reads(|operand| {
                if !crate::item_use::is_callee(value, operand) {
                    given.extend(self.container(body, operand));
                }
            });
            let by = if runs_a_method {
                LeftBy::Program
            } else {
                LeftBy::Given
            };
            self.unknown_code(body, by, given, dest);
        }
        let mut calls_with_element = false;
        value.reads(|operand| calls_with_element |= self.reads_element(body, operand));
        for callee in called.iter().filter(|_| calls_with_element) {
            self.called_with_element(body, callee);
        }
        // An element put into a container as it is read (`held.push(items[i])`).
        let puts_element = smelt_mir::list_escape::rvalue_stored_operands(value)
            .into_iter()
            .any(|operand| self.reads_element(body, operand));
        if puts_element
            || self.stores_absence(body, value, dest)
            || self.literal_loses_absence(body, value, dest)
        {
            self.leave(body, dest, true);
            let on = crate::item_use::ItemUse::of(value).on;
            if let Some(container) = on.and_then(crate::type_param_uses::base_local) {
                self.leave(body, container, true);
            }
        }
        // The list whose length is set, which may leave a gap at its end, or
        // that a slot of is deleted: a local, or one inside a local.
        let sized = if let Rvalue::ListResize { list, .. } | Rvalue::ListVacate { list, .. } = value
        {
            if let Some(whole) = list.local() {
                self.may_leave_unfound(body, whole);
            }
            crate::type_param_uses::base_local(list)
        } else if let Rvalue::ListFromLength { .. } = value {
            self.may_leave_unfound(body, dest);
            Some(dest)
        } else {
            None
        };
        let widened = sized.filter(|list| self.local_mentions(body, *list));
        self.leaves_gap |= widened.is_some();
        if let Some(list) = widened {
            self.leave(body, list, true);
        }
    }

    /// Whether `operand` reads an element of a type parameter in place.
    fn reads_element(&self, body: MirBody<'_>, operand: &Operand) -> bool {
        matches!(operand.place(), Some(Place::Index { base, .. })
            if self.held_type(body, *base)
                .is_none_or(|held| may_be_of_param(self.mir, held)))
    }

    /// Whether `body`, which returns a `return_ty`, returns an optional value at a
    /// type that holds no absence. One that a presence test found there is read
    /// at its present type first.
    fn returns_absence(&self, body: MirBody<'_>, return_ty: TypeId) -> bool {
        let answered = answered_type(self.mir, return_ty);
        handed_out(body.blocks).any(|operand| self.loses_absence(body, operand, answered))
    }

    /// Whether a body with these `blocks`, which returns a `return_ty`, returns
    /// an element of a type parameter as it reads it.
    fn returns_element(&self, return_ty: TypeId, blocks: &[BasicBlock]) -> bool {
        may_be_of_param(self.mir, answered_type(self.mir, return_ty))
            && handed_out(blocks)
                .any(|operand| matches!(operand.place(), Some(Place::Index { .. })))
    }

    /// Record a call of code not known here, `by` whom it is, given the containers
    /// `given` and answering `dest`: it may leave a missing value in any of them. An answer
    /// of type `T | undefined` says itself whether the value is there.
    fn unknown_code(&mut self, body: MirBody<'_>, by: LeftBy, given: Vec<LocalId>, dest: LocalId) {
        let says = body
            .local_decl(dest)
            .is_some_and(|decl| matches!(self.mir.types.get(decl.ty), Some(Type::Optional(..))));
        let answers = !says && self.local_mentions(body, dest);
        let left_in = given
            .into_iter()
            .chain(answers.then_some(dest))
            .map(|local| (body.owner, local));
        match by {
            LeftBy::Program => self.left_in.extend(left_in),
            LeftBy::Given => self.left_by_given.extend(left_in),
        }
    }

    /// The calls among the terminators.
    fn terminator(&mut self, body: MirBody<'_>, terminator: &Terminator, own: &HashSet<LocalId>) {
        let Terminator::Call {
            callee, args, dest, ..
        } = terminator
        else {
            return;
        };
        let answers = self.local_mentions(body, *dest);
        match callee {
            Callee::Static(function, _) | Callee::BaseInit(function) => {
                if let Callee::Static(_, stated) = callee {
                    let lost = self.given_as_present(body, (*function, stated), args);
                    self.left_in.extend(lost);
                }
                self.converts(body, *function, args, *dest);
                if args.iter().any(|operand| self.reads_element(body, operand)) {
                    // Given as it is read, it is in no variable, and may be put in what
                    // is given with it (`add(items[i], list)`).
                    let given = args
                        .iter()
                        .filter_map(|operand| self.container(body, operand));
                    let left: Vec<_> = given.map(|local| (body.owner, local)).collect();
                    self.left_in.extend(left);
                }
                let given = args.iter().any(|operand| self.fillable(body, operand));
                if answers || given {
                    self.calls.insert(*function);
                    let reached = args
                        .iter()
                        .enumerate()
                        .filter(|(_, operand)| self.fillable(body, operand))
                        .filter_map(|(at, operand)| {
                            let local = crate::type_param_uses::base_local(operand)?;
                            Some((Part::Param(at), local))
                        })
                        .chain(answers.then_some((Part::Result, *dest)))
                        .map(|(part, local)| (*function, part, (body.owner, local)))
                        .collect::<Vec<_>>();
                    self.left_by.extend(reached);
                }
            }
            Callee::Op(value, _) => self.rvalue(body, value, *dest, own),
            Callee::Indirect(function) => {
                if args.iter().any(|operand| self.reads_element(body, operand)) {
                    self.called_with_element(body, function);
                }
                if !is_own_closure(function, own) {
                    let given = args
                        .iter()
                        .filter_map(|operand| self.container(body, operand))
                        .collect();
                    self.unknown_code(body, LeftBy::Given, given, *dest);
                }
            }
            Callee::Builtin(_) => {}
        }
    }

    /// Record that `callee`, which may be a function made here, is called with an element
    /// as it is read (`say(items[i])`), be it in a variable or a part of one.
    fn called_with_element(&mut self, body: MirBody<'_>, callee: &Operand) {
        let held = crate::type_param_uses::base_local(callee);
        self.left_in.extend(held.map(|local| (body.owner, local)));
    }

    /// Record the types a call of `callee` with `args`, answering `dest`, gives and
    /// takes.
    fn converts(&mut self, body: MirBody<'_>, callee: FuncId, args: &[Operand], dest: LocalId) {
        let Some(function) = self.mir.function(callee) else {
            return;
        };
        let answer = body
            .local_decl(dest)
            .map(|decl| (function.return_ty, decl.ty));
        let given = function
            .params
            .iter()
            .zip(args)
            .filter_map(|(param, operand)| {
                let declared = function.as_mir_body().local_decl(*param)?.ty;
                let here = crate::place_types::settled_ty(self.mir, body.locals, operand.place()?)?;
                Some((declared, here))
            });
        let slots = given.chain(answer).collect();
        let bases = args.iter().map(crate::type_param_uses::base_local);
        let parts = bases
            .enumerate()
            .filter_map(|(at, local)| Some((Part::Param(at), (body.owner, local?))))
            .chain([(Part::Result, (body.owner, dest))])
            .collect();
        self.converting.push(Converting {
            callee,
            slots,
            parts,
        });
    }

    /// Whether `operand` is a function value that the function did not create itself
    /// and that can leave a missing value here: in what it answers, or in a container
    /// it is called with (`(into: T[]) => void`).
    fn unknown_function(
        &self,
        body: MirBody<'_>,
        operand: &Operand,
        own: &HashSet<LocalId>,
    ) -> bool {
        let leaves = operand
            .local()
            .and_then(|local| body.local_decl(local))
            .is_none_or(|decl| {
                let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, decl.ty).0;
                matches!(
                    self.mir.types.get(payload),
                    Some(Type::Function(function)) if self.mentions(function.return_ty)
                        || function.params.iter().any(|param| self.is_fillable(*param))
                )
            });
        leaves && operand.place().is_some() && !is_own_closure(operand, own)
    }

    /// The local `operand` reads, when a callee can leave a missing value in it.
    fn container(&self, body: MirBody<'_>, operand: &Operand) -> Option<LocalId> {
        crate::type_param_uses::base_local(operand).filter(|_| self.fillable(body, operand))
    }

    /// Whether a callee can leave a missing value in `operand`, or call it with
    /// one: a container or a function that mentions a type parameter, not a bare
    /// value of one. One that can hold none is no part of the flow. An element
    /// (`same(items[i], value)`) is given without the list it is in, so it is one only
    /// where it is such a value itself (`rows[i]`).
    fn fillable(&self, body: MirBody<'_>, operand: &Operand) -> bool {
        let Some(place) = operand.place() else {
            return false;
        };
        if let Some(given) = crate::place_types::settled_ty(self.mir, body.locals, place) {
            return self.is_fillable(given);
        }
        let mut found = false;
        place.read_locals(&mut |local| {
            let decl = body.local_decl(local);
            found |= decl.is_some_and(|own| self.is_fillable(own.ty));
        });
        found
    }

    /// Whether something can be put in a value of type `ty`, or called with it, that
    /// has to do with a type parameter.
    fn is_fillable(&self, ty: TypeId) -> bool {
        self.mentions(ty) && bare_type_param(self.mir, ty).is_none()
    }
}

/// The locals of `body` that only ever hold a closure the function creates:
/// its code is searched with the function's, so calling it tells nothing new.
fn own_closures(body: MirBody<'_>, captured: &HashSet<LocalId>) -> HashSet<LocalId> {
    let mut own = captured.clone();
    let mut other: HashSet<LocalId> = body.params.iter().copied().collect();
    let mut copies = Vec::new();
    for block in body.blocks {
        for statement in &block.statements {
            if let Statement::Assign { dest, value } = statement {
                if let Rvalue::Closure { .. } = value {
                    own.insert(*dest);
                } else if let Rvalue::Use(source) = value
                    && let Some(from) = whole_local(source)
                {
                    copies.push((from, *dest));
                } else {
                    other.insert(*dest);
                }
            } else {
                other.extend(statement.defs());
            }
        }
        other.extend(block.terminator.as_ref().and_then(Terminator::defs));
    }
    follow_copies(&copies, &mut own);
    other.extend(
        copies
            .iter()
            .filter(|(from, _)| !own.contains(from))
            .map(|(_, dest)| *dest),
    );
    follow_copies(&copies, &mut other);
    own.retain(|local| !other.contains(local));
    own
}

/// Add to `locals` every destination of a `(source, destination)` copy that one
/// of them reaches.
fn follow_copies(copies: &[(LocalId, LocalId)], locals: &mut HashSet<LocalId>) {
    loop {
        let known = locals.len();
        for (from, dest) in copies {
            if locals.contains(from) {
                locals.insert(*dest);
            }
        }
        if locals.len() == known {
            return;
        }
    }
}

/// The locals of `closure`'s body that hold one of the `own` closures of the
/// body that creates it.
fn captured_closures(closure: &MirClosure, own: &HashSet<LocalId>) -> HashSet<LocalId> {
    closure
        .captures
        .iter()
        .filter(|capture| own.contains(&capture.source_local))
        .filter_map(|capture| capture.target_local)
        .collect()
}

/// Whether `operand` is one of the `own` closures.
fn is_own_closure(operand: &Operand, own: &HashSet<LocalId>) -> bool {
    whole_local(operand).is_some_and(|local| own.contains(&local))
}

/// The index and list locals of a statement that only reads `list[index]`.
fn guarded_read(statement: &Statement) -> Option<(LocalId, LocalId)> {
    let Statement::Assign {
        value: Rvalue::Use(read),
        ..
    } = statement
    else {
        return None;
    };
    let Place::Index { base, index, .. } = read.place()? else {
        return None;
    };
    whole_local(index).map(|slot| (slot, *base))
}

/// `(index, list)` when the only way into `target` is the true edge of
/// `index < list.length`, computed in the block that branches on it, with an
/// index that is never negative or fractional.
fn entering_guard(
    mir: &Mir,
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    target: BlockId,
) -> Option<(LocalId, LocalId)> {
    let mut entries = smelt_mir::flow_graph::blocks_into(blocks, target);
    let from = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    let Some(Terminator::Switch {
        cond,
        then_block,
        else_block,
    }) = &from.terminator
    else {
        return None;
    };
    if *then_block != target || *else_block == target {
        return None;
    }
    let [
        Statement::Assign {
            dest: length,
            value: Rvalue::Len { operand: list },
        },
        Statement::Assign {
            dest: test,
            value:
                Rvalue::Binary {
                    op: BinOp::Lt,
                    lhs,
                    rhs,
                },
        },
    ] = from.statements.last_chunk()?
    else {
        return None;
    };
    let compares = whole_local(cond) == Some(*test) && whole_local(rhs) == Some(*length);
    let index = whole_local(lhs)?;
    let counts = matches!(
        mir.types.get(local_type(locals, index)?),
        Some(Type::FixedInt(IntWidth::Usize))
    );
    (compares && counts).then_some((index, whole_local(list)?))
}

/// The declared type of `local`.
fn local_type(locals: &[LocalDecl], local: LocalId) -> Option<TypeId> {
    let slot = id_index(local.0, "local index does not fit usize").ok()?;
    locals.get(slot).map(|decl| decl.ty)
}

/// The variable that holds what `statement` stores: the one it defines, or the
/// one with the property or the element it writes.
const fn stored_in(statement: &Statement) -> Option<LocalId> {
    match statement {
        Statement::AssignPlace {
            place: Place::Field { base, .. } | Place::Index { base, .. },
            ..
        } => Some(*base),
        Statement::Assign { .. }
        | Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => statement.defs(),
    }
}

/// The local `operand` reads whole.
pub(crate) fn whole_local(operand: &Operand) -> Option<LocalId> {
    match operand.place()? {
        Place::Local(local) => Some(*local),
        Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => None,
    }
}
