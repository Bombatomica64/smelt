//! The functions a function-typed storage slot provably holds, and their name.
//!
//! A function's name is fixed when the function value is created
//! ([`super::function_name`]). A read whose operand is a local follows that
//! local back to its closure definition; a read whose operand is a *slot* —
//! a class field (`k.handler`, `K.handler` on a per-evaluation statics frame)
//! or a module global (a static field `K.handler`, a module `let`) — is
//! answered here, from every write to that slot in the whole program.
//!
//! # The rule
//!
//! A slot's name is known when every value the program stores into it is a
//! closure definition, and all of those closures report the same name. The
//! stores are:
//!
//! * a global's initializer (`MirGlobalInit::Call`: the value its nullary
//!   initializer function returns) and every `GlobalSet` of it;
//! * a field's `AssignPlace` (`this.f = ..` in a constructor, `k.f = ..`
//!   anywhere), the field initializers of a `Struct` literal, and a
//!   `Place::Global` field projection.
//!
//! A stored value counts as a closure definition when it is an
//! `Rvalue::Closure`, or a local the storing body assigns exactly once (an
//! `undefined` placeholder aside) followed through plain copies to one. Any
//! other stored value — a parameter, a call result, a value read from another
//! slot, a constant — makes the slot's name unknown, and the read keeps the
//! anonymous `""` it answered before.
//!
//! Field slots are keyed by the field's symbol alone, not by its class, so a
//! subclass writing an inherited field, or two classes sharing a field name,
//! are judged together: a disagreement only loses the static answer, never
//! picks the wrong name. An object literal stores into every property of its
//! names that a record type declares.
//!
//! Code without types can store into a slot too, and no statement says so:
//! `Object.assign(one, ..)`, `held[key] = f` on an `any`. Which slots it can
//! reach is what [`UntypedFields`] says. Nothing is known of those: no name, no
//! `length`, no set of functions.
//!
//! # Which functions a called value can be
//!
//! A call asks a wider question ([`SlotFunctions::only_holds`]): not one name,
//! but every function the callee can be. A closure is itself; a global is what is
//! stored into it; a member of a class instance is the methods of its name in
//! every class, the closures stored into the field, and those its getters
//! answer; the answer of a call is what the called functions return. A field
//! stored again with its own value, as a subclass does that declares it anew,
//! gains nothing. What a closure captured is what the local of the body that
//! creates it holds, where that local gets one value. Anything else is not known.
//!
//! # The one item a value is
//!
//! Untyped code gets the declared value of a generic function
//! ([`crate::declared_values`]) where every function that the converted value can
//! be is a value of that one item ([`SlotFunctions::one_item`]). That says which
//! function it is, not that there is one: a place of an optional type is
//! converted as one, and its absent value stays absent.
//!
//! # Requirements
//!
//! Behavior: at every read, whatever has run before, the function that is found
//! is one of the set, or the answer is that the set is not known; a function
//! found where `one_item` names an item is a value of that item. `Called.antt`
//! (`docs/antt-proofs.md`) proves it of a list of facts: the stores, copies,
//! methods, getters and returns of a program, and the slots that code without
//! types can write. It also proves that an object which such code has is in a
//! group [`UntypedFields`] calls open, whatever type it is read at.
//! Trusted is that the facts are the program's: that the scan below sees every
//! statement that stores into a slot, and `UntypedFields` every way from a
//! record to a value without a type.
//! Type preservation: the answer is a string constant, a number or a choice
//! between two calls; no value changes type.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::opt::shared_locals::SharedLocals;
use smelt_mir::{
    BasicBlock, BodyOwner, Callee, ClosureId, Constant, GlobalProjection, HirOrigin, LocalDecl,
    LocalId, Mir, MirBody, MirClosure, MirGlobalInit, Operand, Place, Rvalue, SiteLookup,
    Statement, Terminator,
};

use crate::untyped_fields::UntypedFields;

#[cfg(test)]
mod cases;

/// How many `a = b` copies are followed back to a closure definition.
const COPY_CHAIN_LIMIT: usize = 16;

/// A storage slot a function value can be read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum FunctionSlot {
    /// A module global, by index into `Mir::globals`.
    Global(u32),
    /// A class field, by field symbol (every class's field of that name).
    Field(Symbol),
}

/// Where a called value comes from.
#[derive(Clone, Debug)]
pub(super) enum HeldFunction {
    /// The function of one body.
    Body(BodyOwner),
    /// A module global, by index into `Mir::globals`.
    Global(u32),
    /// A member of a value of type `receiver`: a method, a data field, or what
    /// a getter answers.
    Field {
        /// The type of the receiver.
        receiver: TypeId,
        /// The member.
        field: Symbol,
    },
    /// The answer of a call of the function inside.
    Answer(Box<Self>),
    /// What a closure captured in this local of its own.
    Captured(ClosureId, LocalId),
}

impl HeldFunction {
    /// Where `operand`, read in `body` of `mir`, comes from.
    pub(super) fn of(
        mir: &Mir,
        body: &OwnBody<'_>,
        locals: &[LocalDecl],
        operand: &Operand,
    ) -> Option<Self> {
        let mut read = operand.clone();
        let mut calls = 0_usize;
        let mut held = None;
        for _ in 0..COPY_CHAIN_LIMIT {
            let (Operand::Copy(place) | Operand::Move(place)) = &read else {
                return None;
            };
            if let Place::Field { base, field } = place {
                if is_call_member(mir, *field) {
                    read = Operand::Copy(Place::Local(*base));
                    continue;
                }
                held = Some(Self::Field {
                    receiver: locals.get(base.index())?.ty,
                    field: *field,
                });
                break;
            }
            let next = match operand_source(body, &read)? {
                Written::Value(Rvalue::Closure { id, .. }) => {
                    held = Some(Self::Body(BodyOwner::Closure(*id)));
                    break;
                }
                Written::Value(Rvalue::GlobalGet { global }) => {
                    held = Some(Self::Global(*global));
                    break;
                }
                Written::Value(
                    Rvalue::Use(source)
                    // A receiver installed for its calls leaves it that function.
                    | Rvalue::BindThis { callee: source, .. }
                    | Rvalue::BindOwnThis { callee: source }
                    // What an optional holds, once it is known to be there.
                    | Rvalue::PresentValue { value: source, .. },
                ) => source.clone(),
                Written::Value(Rvalue::ClosureCall { callee, .. })
                | Written::Answer(Callee::Indirect(callee)) => {
                    calls = calls.saturating_add(1);
                    callee.clone()
                }
                Written::Answer(Callee::Static(function, _)) => {
                    calls = calls.saturating_add(1);
                    held = Some(Self::Body(BodyOwner::Function(*function)));
                    break;
                }
                Written::Captured(closure, local) => {
                    held = Some(Self::Captured(closure, local));
                    break;
                }
                Written::Value(_) | Written::Answer(_) => return None,
            };
            read = next;
        }
        Some((0..calls).fold(held?, |function, _| Self::Answer(Box::new(function))))
    }
}

/// Whether `field` is the function of a callable record: a call of the record
/// is a call of it.
fn is_call_member(mir: &Mir, field: Symbol) -> bool {
    mir.symbols.get(field) == Some(smelt_stdlib::runtime_symbols::markers::SMELT_CALL)
}

/// The parameters and blocks of a function or closure that a call can run.
#[derive(Clone, Copy)]
pub(super) struct CalledBody<'m> {
    /// Its parameters.
    pub(super) params: &'m [LocalId],
    /// The position of its rest list.
    pub(super) rest: Option<usize>,
    /// Its blocks.
    pub(super) blocks: &'m [BasicBlock],
}

impl<'m> CalledBody<'m> {
    /// What a call of the function `owner` names runs.
    fn of(mir: &'m Mir, owner: BodyOwner) -> Option<Self> {
        let (params, rest, blocks) = match owner {
            BodyOwner::Function(id) => {
                let function = mir.function(id)?;
                (&function.params, function.rest, &function.blocks)
            }
            BodyOwner::Closure(id) => {
                let closure = mir.closure(id)?;
                (&closure.params, closure.rest, &closure.blocks)
            }
        };
        Some(Self {
            params,
            rest,
            blocks,
        })
    }
}

/// What the program stores into one slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotContents {
    /// Only closures whose shared name is this (`None`: anonymous); the first
    /// one seen is kept to answer its definition.
    Closures(Option<Symbol>, ClosureId),
    /// Something that is not a closure definition, or closures of different
    /// names.
    Unknown,
    /// No function: `undefined` or `null`.
    Absent,
}

/// What writes a local.
enum Written<'b> {
    /// This value.
    Value(&'b Rvalue),
    /// The answer of this callee.
    Answer(&'b Callee),
    /// The creation of this closure, which captured the local.
    Captured(ClosureId, LocalId),
}

/// A body, with the locals of it that some closure can change.
pub(super) struct OwnBody<'b> {
    /// Its blocks.
    blocks: &'b [BasicBlock],
    /// The closure it is the body of.
    closure: Option<&'b MirClosure>,
    /// Whether a statement elsewhere can write a local.
    is_shared: Box<dyn Fn(LocalId) -> bool + 'b>,
}

impl<'b> OwnBody<'b> {
    /// The body `body` of `mir`, which `shared` was computed for.
    pub(super) fn of(mir: &'b Mir, body: MirBody<'b>, shared: &'b SharedLocals) -> Self {
        let written = shared.of_body(body.owner);
        let closure = match body.owner {
            BodyOwner::Closure(id) => mir.closure(id),
            BodyOwner::Function(_) => None,
        };
        Self::with(body.blocks, closure, move |local| {
            written.is_some_and(|locals| locals.contains(&local))
        })
    }

    /// The body made of `blocks`, of `closure` where it is one's, where a local
    /// that `is_shared` can be written by a statement elsewhere.
    pub(super) fn with(
        blocks: &'b [BasicBlock],
        closure: Option<&'b MirClosure>,
        is_shared: impl Fn(LocalId) -> bool + 'b,
    ) -> Self {
        Self {
            blocks,
            closure,
            is_shared: Box::new(is_shared),
        }
    }

    /// The closure this body is of, where its creation put a value in `local`.
    fn capturing(&self, local: LocalId) -> Option<ClosureId> {
        let closure = self.closure?;
        let mut targets = closure.captures.iter().map(|capture| capture.target_local);
        targets
            .any(|target| target == Some(local))
            .then_some(closure.id)
    }
}

/// Every function-typed slot's stores, computed once per program.
#[derive(Debug, Default)]
pub(crate) struct SlotFunctions {
    /// Contents per slot; a slot never stored to is absent.
    slots: HashMap<FunctionSlot, SlotContents>,
    /// Every closure stored into each slot, whatever its name; `None` for a slot
    /// something else is stored into.
    stored: HashMap<FunctionSlot, Option<Vec<ClosureId>>>,
    /// The closures a function answers, for one that answers nothing else.
    answers: HashMap<BodyOwner, Vec<ClosureId>>,
    /// Where a captured function comes from, for a local that gets one value.
    captured: HashMap<(ClosureId, LocalId), HeldFunction>,
    /// The slots that code without types can store into.
    untyped: UntypedFields,
}

impl SlotFunctions {
    /// Scan every function and closure body of `mir`; `views` are its views.
    pub(crate) fn of(mir: &Mir, views: &crate::structural_views::StructuralViews) -> Self {
        Self::where_untyped(
            mir,
            UntypedFields::of(mir, views.untyped_records(mir).clone()),
        )
    }

    /// [`Self::of`], where code without types can store into `untyped`.
    pub(super) fn where_untyped(mir: &Mir, untyped: UntypedFields) -> Self {
        let mut slots = Self {
            untyped,
            ..Self::default()
        };
        let properties = properties_by_name(mir);
        let shared = SharedLocals::of(mir);
        slots.captured = captured_functions(mir, &shared);
        for body in mir.bodies() {
            if let Some(closures) = returned_closures(&OwnBody::of(mir, body, &shared)) {
                slots.answers.insert(body.owner, closures);
            }
        }
        for (position, global) in mir.globals.iter().enumerate() {
            let Ok(index) = u32::try_from(position) else {
                continue;
            };
            let contents = match &global.init {
                MirGlobalInit::Call(function) => {
                    slots.answers.get(&BodyOwner::Function(*function)).cloned()
                }
                MirGlobalInit::Constant(
                    Constant::Undefined | Constant::None | Constant::Declined,
                ) => Some(Vec::new()),
                MirGlobalInit::Constant(_) => None,
            };
            let slot = FunctionSlot::Global(index);
            match contents {
                Some(closures) if closures.is_empty() => slots.record(slot, SlotContents::Absent),
                Some(closures) => {
                    for id in closures {
                        slots.record(slot, closure_contents(mir, id));
                    }
                }
                None => slots.record(slot, SlotContents::Unknown),
            }
        }
        for body in mir.bodies() {
            slots.scan_body(mir, body, &shared);
            slots.scan_literals(mir, body, &properties, &shared);
        }
        slots
    }

    /// The closure every store into `slot` creates, when they agree on one
    /// name: the first such closure (its name is the slot's name).
    pub(super) fn closure(&self, slot: FunctionSlot) -> Option<ClosureId> {
        if self.is_untyped(slot) {
            return None;
        }
        match self.slots.get(&slot)? {
            SlotContents::Closures(_, closure) => Some(*closure),
            SlotContents::Unknown | SlotContents::Absent => None,
        }
    }

    /// Whether code without types can store into `slot`: no statement then says
    /// what it holds.
    pub(super) fn is_untyped(&self, slot: FunctionSlot) -> bool {
        match slot {
            FunctionSlot::Global(global) => self.untyped.has_global(global),
            FunctionSlot::Field(field) => self.untyped.has_member(field),
        }
    }

    /// Whether `held` can only be functions that `accepts` takes.
    pub(super) fn only_holds(
        &self,
        mir: &Mir,
        held: &HeldFunction,
        accepts: impl Fn(CalledBody<'_>) -> bool,
    ) -> bool {
        self.only_runs(mir, held, |owner| {
            CalledBody::of(mir, owner).is_some_and(&accepts)
        })
    }

    /// Whether a call of `held` can only run bodies that `accepts` takes.
    pub(super) fn only_runs(
        &self,
        mir: &Mir,
        held: &HeldFunction,
        accepts: impl Fn(BodyOwner) -> bool,
    ) -> bool {
        self.functions(mir, held)
            .is_some_and(|functions| functions.into_iter().all(accepts))
    }

    /// Lets code without types store into the static fields of `class`.
    pub(super) fn open_class(&mut self, mir: &Mir, class: Symbol) {
        self.untyped.open_class(mir, class);
    }

    /// The function item that `held` is a value of whichever function it is, by
    /// the one of them that is stored first; `None` where it can be something
    /// else, or where what it can be is not known.
    pub(super) fn one_item<'m>(&self, mir: &'m Mir, held: &HeldFunction) -> Option<&'m MirClosure> {
        let functions = self.functions(mir, held)?;
        let mut wrappers = functions.iter().map(|owner| match owner {
            BodyOwner::Closure(id) => mir.closure(*id),
            BodyOwner::Function(_) => None,
        });
        let first = wrappers.next()??;
        let item = first.function_item_key?;
        wrappers
            .all(|other| other.is_some_and(|wrapper| wrapper.function_item_key == Some(item)))
            .then_some(first)
    }

    /// Every function `held` can be, when they are known: the one of the body,
    /// those stored into the global, or, for a member, the methods of its name,
    /// the closures stored into the field and those its getters answer.
    fn functions(&self, mir: &Mir, held: &HeldFunction) -> Option<Vec<BodyOwner>> {
        let closures = |ids: &[ClosureId]| ids.iter().copied().map(BodyOwner::Closure).collect();
        match held {
            HeldFunction::Body(owner) => Some(vec![*owner]),
            HeldFunction::Global(global) => {
                let slot = FunctionSlot::Global(*global);
                if self.is_untyped(slot) {
                    return None;
                }
                self.stored.get(&slot)?.as_deref().map(closures)
            }
            HeldFunction::Captured(closure, local) => {
                self.functions(mir, self.captured.get(&(*closure, *local))?)
            }
            HeldFunction::Answer(function) => {
                let mut answered = Vec::new();
                for owner in self.functions(mir, function)? {
                    answered.extend(closures(self.answers.get(&owner)?));
                }
                Some(answered)
            }
            HeldFunction::Field { receiver, field } => {
                // What an interface declares can be written through any record.
                let is_own = matches!(mir.types.get(*receiver), Some(Type::Class { name, .. })
                    if mir.has_class(*name)
                        && !mir.has_interface(*name)
                        && !crate::classes::class_name_renders_erased(mir, *name));
                if !is_own || self.is_untyped(FunctionSlot::Field(*field)) {
                    return None;
                }
                let mut members: Vec<BodyOwner> = mir
                    .functions
                    .iter()
                    .filter(|function| {
                        matches!(function.origin, HirOrigin::ClassMethod { method, .. } if method == *field)
                    })
                    .map(|function| BodyOwner::Function(function.id))
                    .collect();
                let descriptors = mir.classes.iter().flat_map(|class| &class.descriptors);
                for descriptor in descriptors.filter(|descriptor| descriptor.name == *field) {
                    let getter = BodyOwner::Function(descriptor.getter?);
                    members.extend(closures(self.answers.get(&getter)?));
                }
                if let Some(stored) = self.stored.get(&FunctionSlot::Field(*field)) {
                    members.extend(closures(stored.as_deref()?));
                }
                (!members.is_empty()).then_some(members)
            }
        }
    }

    /// Merge one store's `contents` into `slot`.
    fn record(&mut self, slot: FunctionSlot, contents: SlotContents) {
        let stored = self.stored.entry(slot).or_insert_with(|| Some(Vec::new()));
        match contents {
            SlotContents::Closures(_, closure) => {
                if let Some(all) = stored {
                    all.push(closure);
                }
            }
            SlotContents::Unknown => *stored = None,
            SlotContents::Absent => {}
        }
        let merged = match (self.slots.get(&slot), contents) {
            (None, first_store) => first_store,
            (Some(SlotContents::Closures(seen, first)), SlotContents::Closures(name, _))
                if *seen == name =>
            {
                SlotContents::Closures(name, *first)
            }
            _ => SlotContents::Unknown,
        };
        self.slots.insert(slot, merged);
    }

    /// Record every slot store in one body.
    fn scan_body(&mut self, mir: &Mir, scanned: MirBody<'_>, shared: &SharedLocals) {
        let body = &OwnBody::of(mir, scanned, shared);
        let stores = body.blocks.iter().flat_map(|block| &block.statements);
        for statement in stores {
            let (slot, value) = match statement {
                Statement::AssignPlace {
                    place: Place::Field { field, .. },
                    value,
                } => (FunctionSlot::Field(*field), value),
                Statement::AssignPlace {
                    place:
                        Place::Global {
                            projection: GlobalProjection::Field(field),
                            ..
                        },
                    value,
                } => (FunctionSlot::Field(*field), value),
                Statement::Assign { value, .. }
                | Statement::AssignPlace { value, .. }
                | Statement::DictEntryUpdate { value, .. } => {
                    self.scan_nested_stores(mir, body, value);
                    continue;
                }
                Statement::StorageLive(_) => continue,
            };
            if let FunctionSlot::Field(field) = slot
                && reads_field(mir, scanned, body, value, field)
            {
                continue;
            }
            let contents = stored_closure(mir, body, value);
            self.record(slot, contents);
            self.scan_nested_stores(mir, body, value);
        }
    }

    /// Record what the literals of one body store into the properties they
    /// name: `{ say: f }` is an object of any record type that declares `say`.
    fn scan_literals(
        &mut self,
        mir: &Mir,
        body: MirBody<'_>,
        properties: &HashMap<&str, HashSet<Symbol>>,
        shared: &SharedLocals,
    ) {
        let own = OwnBody::of(mir, body, shared);
        let values = body.blocks.iter().flat_map(BasicBlock::values);
        for value in values {
            let Rvalue::Dict(entries) = value else {
                continue;
            };
            for (key, stored) in entries {
                let Operand::Const(Constant::String(name)) = key else {
                    continue;
                };
                let ty = crate::record_identity::operand_type(mir, body.locals, stored);
                if ty.is_some_and(|held| is_never_function(mir, held)) {
                    continue;
                }
                for field in properties.get(name.as_str()).into_iter().flatten() {
                    let contents = operand_closure(mir, &own, stored);
                    self.record(FunctionSlot::Field(*field), contents);
                }
            }
        }
    }

    /// Record the stores an rvalue makes besides its destination: a
    /// `GlobalSet` and a `Struct` literal's field initializers.
    fn scan_nested_stores(&mut self, mir: &Mir, body: &OwnBody<'_>, rvalue: &Rvalue) {
        if let Rvalue::GlobalSet { global, value } = rvalue {
            let contents = operand_closure(mir, body, value);
            self.record(FunctionSlot::Global(*global), contents);
        }
        if let Rvalue::Struct { fields, .. } = rvalue {
            for (field, initializer) in fields {
                let contents = operand_closure(mir, body, initializer);
                self.record(FunctionSlot::Field(*field), contents);
            }
        }
    }
}

/// The properties that the records of `mir` declare, by their name in source.
fn properties_by_name(mir: &Mir) -> HashMap<&str, HashSet<Symbol>> {
    let mut named: HashMap<&str, HashSet<Symbol>> = HashMap::new();
    let classes = mir.classes.iter().map(|class| class.name);
    let interfaces = mir.interfaces.iter().map(|interface| interface.name);
    for record in classes.chain(interfaces) {
        for (name, field) in crate::classify::record_properties(mir, record) {
            named.entry(name).or_default().insert(field.name);
        }
    }
    named
}

/// Whether no value of type `ty` is a function.
fn is_never_function(mir: &Mir, ty: TypeId) -> bool {
    matches!(
        mir.types.get(ty),
        Some(
            Type::Bool
                | Type::String
                | Type::Float
                | Type::Int
                | Type::BigInt
                | Type::Symbol
                | Type::None(_)
                | Type::List(_)
                | Type::Tuple(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
        )
    )
}

/// Whether `value` is what the field `field` of some record held: storing it
/// there again, as a subclass does that declares the field anew, brings no other
/// function. What a value without a type answers for that name can be any.
fn reads_field(
    mir: &Mir,
    scanned: MirBody<'_>,
    body: &OwnBody<'_>,
    value: &Rvalue,
    field: Symbol,
) -> bool {
    let is_record = |base: &LocalId| {
        let held = scanned.local_decl(*base).map(|decl| decl.ty);
        matches!(held.and_then(|ty| mir.types.get(ty)), Some(Type::Class { name, .. })
            if !crate::classes::class_name_renders_erased(mir, *name))
    };
    let is_that_field = |operand: &Operand| {
        matches!(operand.place(), Some(Place::Field { base, field: read })
            if *read == field && is_record(base))
    };
    let read = |rvalue: &Rvalue| {
        matches!(rvalue, Rvalue::Use(operand) | Rvalue::UnknownCast { value: operand, .. }
            if is_that_field(operand))
    };
    read(value)
        || matches!(value, Rvalue::Use(operand)
            if matches!(operand_source(body, operand), Some(Written::Value(source)) if read(source)))
}

/// Where each captured function of `mir` comes from.
///
/// A closure can run at any time after it is created, so a local that gets a
/// second value is left out. Before it has its one value there is no function.
fn captured_functions(
    mir: &Mir,
    shared: &SharedLocals,
) -> HashMap<(ClosureId, LocalId), HeldFunction> {
    let mut found = HashMap::new();
    for (closure, lookup) in mir.closures.iter().zip(mir.closure_sites()) {
        let SiteLookup::One(site) = lookup else {
            continue;
        };
        let Some(creator) = mir.body(site.owner) else {
            continue;
        };
        for capture in &closure.captures {
            let present = match mir.types.get(capture.ty) {
                Some(Type::Optional(payload, _)) => *payload,
                _ => capture.ty,
            };
            let is_function = matches!(mir.types.get(present), Some(Type::Function(_)));
            let (true, Some(target)) = (is_function, capture.target_local) else {
                continue;
            };
            let source = Operand::Copy(Place::Local(capture.source_local));
            let own = OwnBody::of(mir, creator, shared);
            if let Some(held) = HeldFunction::of(mir, &own, creator.locals, &source) {
                found.insert((closure.id, target), held);
            }
        }
    }
    found
}

/// The closures a body returns, when every `return` returns one.
fn returned_closures(body: &OwnBody<'_>) -> Option<Vec<ClosureId>> {
    let returned = body
        .blocks
        .iter()
        .filter_map(|block| match &block.terminator {
            Some(Terminator::Return(operand)) => Some(match operand_source(body, operand) {
                Some(Written::Value(Rvalue::Closure { id, .. })) => Some(*id),
                _ => None,
            }),
            _ => None,
        });
    returned
        .collect::<Option<Vec<_>>>()
        .filter(|closures| !closures.is_empty())
}

/// The closure a stored rvalue creates.
fn stored_closure(mir: &Mir, body: &OwnBody<'_>, value: &Rvalue) -> SlotContents {
    if let Rvalue::Closure { id, .. } = value {
        return closure_contents(mir, *id);
    }
    if let Rvalue::Use(operand) = value {
        return operand_closure(mir, body, operand);
    }
    SlotContents::Unknown
}

/// The closure an operand of a body holds, followed through the body's
/// single-assignment locals.
fn operand_closure(mir: &Mir, body: &OwnBody<'_>, operand: &Operand) -> SlotContents {
    if matches!(
        operand,
        Operand::Const(Constant::Undefined | Constant::None | Constant::Declined)
    ) {
        return SlotContents::Absent;
    }
    match operand_source(body, operand) {
        Some(Written::Value(Rvalue::Closure { id, .. })) => closure_contents(mir, *id),
        _ => SlotContents::Unknown,
    }
}

/// What an operand of a body was first computed by, followed through copies
/// between the body's single-assignment locals.
fn operand_source<'b>(body: &OwnBody<'b>, operand: &Operand) -> Option<Written<'b>> {
    let (Operand::Copy(Place::Local(mut local)) | Operand::Move(Place::Local(mut local))) =
        operand.clone()
    else {
        return None;
    };
    for _ in 0..COPY_CHAIN_LIMIT {
        // Whether another body writes it is asked where it was captured.
        if let Some(closure) = body.capturing(local) {
            return Some(Written::Captured(closure, local));
        }
        // A closure that writes it can have run since.
        if (body.is_shared)(local) {
            return None;
        }
        let value = single_write(body.blocks, local)?;
        let Written::Value(Rvalue::Use(
            Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
        )) = value
        else {
            return Some(value);
        };
        local = *source;
    }
    None
}

/// A closure definition's contents: its name and itself.
fn closure_contents(mir: &Mir, id: ClosureId) -> SlotContents {
    usize::try_from(id.0)
        .ok()
        .and_then(|index| mir.closures.get(index))
        .map_or(SlotContents::Unknown, |closure| {
            SlotContents::Closures(closure.name, id)
        })
}

/// The one write of `local` in a body, ignoring an `undefined` placeholder
/// (`let f: F;`), or `None` when it is written by anything else (a second
/// write, a dict-entry binding, a caller or capture).
fn single_write(blocks: &[BasicBlock], local: LocalId) -> Option<Written<'_>> {
    let mut found = None;
    for block in blocks {
        let (dest, unwind, callee) = match &block.terminator {
            Some(Terminator::Call {
                dest,
                unwind,
                callee,
                ..
            }) => (dest, unwind, Some(callee)),
            Some(Terminator::Await { dest, unwind, .. }) => (dest, unwind, None),
            _ => continue,
        };
        let catches =
            |handler: &smelt_mir::ExceptionHandler| handler.exception_local == Some(local);
        if unwind.as_ref().is_some_and(catches) {
            return None;
        }
        if *dest == local && found.replace(Written::Answer(callee?)).is_some() {
            return None;
        }
    }
    for statement in blocks.iter().flat_map(|block| &block.statements) {
        if let Statement::DictEntryUpdate { current, .. } = statement
            && *current == local
        {
            return None;
        }
        let value = if let Statement::Assign { dest, value } = statement
            && *dest == local
        {
            value
        } else if let Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        } = statement
            && *dest == local
        {
            value
        } else {
            continue;
        };
        if matches!(value, Rvalue::Use(Operand::Const(Constant::Undefined))) {
            continue;
        }
        if found.replace(Written::Value(value)).is_some() {
            return None;
        }
    }
    found
}
