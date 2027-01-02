//! The records some code without their type may add a property to.
//!
//! ```ts
//! interface Point { x: number; y: number }
//! function label(value: any) { value.label = 3; }
//! const p: Point = { x: 1, y: 2 };
//! label(p);                          // `p` has a `label` now
//! ```
//!
//! `crate::untyped_records` names every record that goes to a value without a type.
//! Most code it goes to only reads it, so this looks for who writes.
//!
//! # The rule
//!
//! Two values are in one group where one may be the other, and each group has a
//! second one for all that its objects hold, at any depth. A statement joins the
//! groups of what it moves. A call does to its own arguments and result what the function
//! does to its parameters and what it returns: it joins those that are joined there, and
//! marks those that are written there, so two callers of one function are not mixed up.
//! Then what a caller marks is marked in the function too: a callback it passes may write
//! an object that only the function has. That goes no further up. `proofs/src/Added.antt`
//! proves that the two passes reach every place such an object is seen at. A
//! function value holds its parameters, its result and its captures, so a callback is
//! followed to wherever it is called. A method that is found by its name on an object may
//! be any method of that name: there is one function for each name, which calls them all,
//! and one that calls those, for a method read at a computed key. An operation that is not
//! known here may do anything with its operands: all it is given and all it gives become
//! one group. What is thrown may be caught by any `catch`.
//!
//! A write through a value that has no record type marks its group. A record is named
//! when a value of its type is in a marked group, or is held by one that is.
//!
//! A write of a record at a key that may be any text adds a property too
//! (`Need::KeptKeys`). A read at such a key asks the object for it, so only who lists what
//! an object owns has to know ([`Added::at_text_keys`]).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the records it finds are read by the preparation of the program"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::stray_properties::receiver_types;
use smelt_mir::{
    BasicBlock, BodyOwner, Callee, GlobalProjection, LocalId, Mir, MirBody, MirGlobalInit, Operand,
    Place, Rvalue, Statement, Terminator,
};

use crate::emitter::live_view::{is_property_dictionary, is_untyped_object};
use crate::runtime_demand::class_with_a_text_key;
use crate::untyped_records::records_within;

/// Which code without the type of a record is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Writers {
    /// All of it.
    Every,
    /// Not that which knows the record as a typed dictionary, or as one of several types:
    /// what it writes has the type of the dictionary's entries.
    Untyped,
}

/// The types of the values that code without their type may write a property of.
#[derive(Debug, Default)]
pub(crate) struct Written {
    /// Those such an object itself has.
    own: HashSet<TypeId>,
    /// Those of a value that holds such an object, at any depth.
    held: HashSet<TypeId>,
}

impl Written {
    /// The records among them.
    pub(crate) fn records(&self, mir: &Mir) -> HashSet<Symbol> {
        let own = self.own.iter();
        own.flat_map(|ty| crate::prepared::object_records(&mir.types, *ty))
            .chain(records_within(mir, self.held.iter().copied()))
            .collect()
    }

    /// The typed dictionaries among them.
    pub(crate) fn dictionaries(&self, mir: &Mir) -> HashSet<TypeId> {
        let is_dictionary = |ty: &TypeId| is_property_dictionary(mir, *ty);
        let own = self.own.iter();
        let mut found: HashSet<TypeId> = own
            .flat_map(|ty| receiver_types(&mir.types, *ty))
            .filter(is_dictionary)
            .collect();
        let fields = records_within(mir, self.held.iter().copied())
            .into_iter()
            .flat_map(|record| crate::classify::record_fields(mir, record))
            .map(|field| field.ty);
        for ty in self.held.iter().copied().chain(fields) {
            mir.types.for_each_part(ty, |part, _| {
                found.extend(Some(part).filter(is_dictionary));
            });
        }
        found
    }
}

/// What a write may add a property to.
pub(crate) struct Added {
    /// What is written through a value that has no record type.
    pub(crate) untyped: Written,
    /// The records of it, and the ones written at a key that may be any text. Empty where no
    /// record is.
    pub(crate) at_text_keys: HashSet<Symbol>,
}

/// What code of `mir` that is one of `writers` writes a property of.
pub(crate) fn written(mir: &Mir, writers: Writers) -> Written {
    let mut groups = Groups::settled(mir, writers);
    groups.enter_calls();
    groups.written_types()
}

/// What a write of `mir` may add a property to.
pub(crate) fn added(mir: &Mir) -> Added {
    let mut groups = Groups::settled(mir, Writers::Every);
    let without_keys = groups.sets.written.clone();
    groups.enter_calls();
    let untyped = groups.written_types();
    let keyed = std::mem::take(&mut groups.at_text_keys);
    if keyed.is_empty() {
        let at_text_keys = HashSet::new();
        return Added {
            untyped,
            at_text_keys,
        };
    }
    // What is joined does not depend on what is written: only the marks go round again.
    groups.sets.written = without_keys;
    for member in keyed {
        groups.sets.mark(member);
    }
    groups.settle_calls();
    groups.enter_calls();
    Added {
        untyped,
        at_text_keys: groups.written_types().records(mir),
    }
}

/// A value of the program: a member of [`Sets`] for what it is, and one for all that it
/// holds.
#[derive(Clone, Copy)]
struct Value {
    /// The value itself.
    itself: usize,
    /// What it holds, at any depth.
    held: usize,
}

/// Disjoint sets, some of them written.
#[derive(Default)]
struct Sets {
    /// What each member was joined with; itself where it stands for its set.
    joined: Vec<usize>,
    /// The members that stand for a set something was written through.
    written: HashSet<usize>,
}

impl Sets {
    /// A value in two sets of its own.
    fn value(&mut self) -> Value {
        let [itself, held] = [(); 2].map(|()| {
            let next = self.joined.len();
            self.joined.push(next);
            next
        });
        Value { itself, held }
    }

    /// The member that stands for the set of `member`.
    fn find(&mut self, mut member: usize) -> usize {
        while let Some(next) = self.joined.get(member).copied()
            && next != member
        {
            let after = self.joined.get(next).copied().unwrap_or(next);
            if let Some(short) = self.joined.get_mut(member) {
                *short = after;
            }
            member = after;
        }
        member
    }

    /// Whether something was written through a member of the set of `member`.
    fn is_written(&mut self, member: usize) -> bool {
        let set = self.find(member);
        self.written.contains(&set)
    }

    /// Mark the set of `member` as written; whether it was not.
    fn mark(&mut self, member: usize) -> bool {
        let set = self.find(member);
        self.written.insert(set)
    }

    /// Make one set of those of `one` and `other`; whether they were two.
    fn join(&mut self, one: usize, other: usize) -> bool {
        let (from, into) = (self.find(one), self.find(other));
        if let Some(stands) = self.joined.get_mut(from) {
            *stands = into;
        }
        if self.written.contains(&from) {
            self.written.insert(into);
        }
        from != into
    }
}

/// The values of a body.
struct BodyValues {
    /// What it returns.
    returned: Value,
    /// Its locals.
    locals: Vec<Value>,
}

/// The groups of the values of a program.
struct Groups<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// Whose writes count.
    writers: Writers,
    /// The groups.
    sets: Sets,
    /// The records written at a key that may be any text.
    at_text_keys: Vec<usize>,
    /// The values of each body.
    bodies: HashMap<BodyOwner, BodyValues>,
    /// Each global.
    globals: Vec<Value>,
    /// Whatever is thrown, wherever it is caught.
    thrown: Value,
    /// The calls of functions of the program.
    calls: Vec<Call>,
    /// For each name of a method, a function that calls all methods of that name: its
    /// receiver, and what goes in and out. The one without a name calls those.
    methods: HashMap<Option<Symbol>, Value>,
}

/// A call of a function of the program.
struct Call {
    /// Each value that goes in or out, as the function has it and as the caller does.
    values: Vec<(usize, usize)>,
}

impl<'mir> Groups<'mir> {
    /// The values of `mir` that are one object in one group, and the groups `writers` write
    /// marked, except for what the callers of a function mark.
    fn settled(mir: &'mir Mir, writers: Writers) -> Self {
        let mut groups = Self::of(mir, writers);
        groups.initial_globals();
        groups.join_methods();
        for body in mir.bodies() {
            for block in body.blocks {
                groups.block(body, block);
            }
        }
        groups.settle_calls();
        groups
    }

    /// Each value of `mir` in a group of its own.
    fn of(mir: &'mir Mir, writers: Writers) -> Self {
        let mut sets = Sets::default();
        let bodies = mir.bodies().map(|body| {
            let values = BodyValues {
                returned: sets.value(),
                locals: body.locals.iter().map(|_| sets.value()).collect(),
            };
            (body.owner, values)
        });
        Self {
            mir,
            writers,
            at_text_keys: Vec::new(),
            bodies: bodies.collect(),
            globals: mir.globals.iter().map(|_| sets.value()).collect(),
            thrown: sets.value(),
            sets,
            calls: Vec::new(),
            methods: HashMap::new(),
        }
    }

    /// A method read by its name may be any method of that name, and one read at a computed
    /// key may be any method.
    fn join_methods(&mut self) {
        let any = self.sets.value();
        for function in &self.mir.functions {
            let Some(name) = crate::classes::class_method_name(function) else {
                continue;
            };
            let known = self.methods.get(&Some(name)).copied();
            let named = known.unwrap_or_else(|| {
                let first = self.sets.value();
                self.methods.insert(Some(name), first);
                self.link(first, any);
                first
            });
            let inside = function.as_mir_body();
            let taken = function.params.iter().map(|own| self.local(inside, *own));
            let mut values = Vec::new();
            for (index, value) in taken.chain([self.returned(inside.owner)]).enumerate() {
                let Some(value) = value else { continue };
                let itself = if index == 0 { named.itself } else { named.held };
                values.extend([(value.itself, itself), (value.held, named.held)]);
            }
            self.calls.push(Call { values });
        }
        self.methods.insert(None, any);
    }

    /// `own` calls the function that `inside` stands for.
    fn link(&mut self, inside: Value, own: Value) {
        let values = vec![(inside.itself, own.itself), (inside.held, own.held)];
        self.calls.push(Call { values });
    }

    /// Where `place` may be a method of `owner`, what it takes and gives is held there.
    fn read_method(&mut self, body: MirBody<'_>, place: &Place, owner: Value) {
        let read = crate::place_types::place_ty(self.mir, body.locals, place);
        let name = match place {
            Place::Field { field, .. }
            | Place::Global {
                projection: GlobalProjection::Field(field),
                ..
            } if read.is_none_or(|ty| may_be_function(self.mir, ty)) => Some(*field),
            // An entry of a list or a dictionary has a type.
            Place::Index { .. }
            | Place::Global {
                projection: GlobalProjection::Index { .. },
                ..
            } if read.is_none() => None,
            Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                return;
            }
        };
        if let Some(named) = self.methods.get(&name).copied() {
            self.link(named, owner);
        }
    }

    /// Each global is what its initializer returns.
    fn initial_globals(&mut self) {
        for (global, value) in self.mir.globals.iter().zip(self.globals.clone()) {
            if let MirGlobalInit::Call(function) = &global.init
                && let Some(target) = self.mir.function(*function)
                && let Some(result) = self.returned(target.as_mir_body().owner)
            {
                self.same(value, result);
            }
        }
    }

    /// Do at each call what the function does, until no call changes what the function it
    /// is in does.
    fn settle_calls(&mut self) {
        self.at_each_call(Self::settle_call);
    }

    /// Mark in each function what its callers mark.
    fn enter_calls(&mut self) {
        self.at_each_call(Self::enter_call);
    }

    /// Do `pass` at each call until it changes nothing.
    fn at_each_call(&mut self, pass: fn(&mut Self, &Call) -> bool) {
        let calls = std::mem::take(&mut self.calls);
        let mut changed = true;
        while std::mem::take(&mut changed) {
            for call in &calls {
                changed |= pass(self, call);
            }
        }
        self.calls = calls;
    }

    /// The types of the values in a group that is marked.
    fn written_types(&mut self) -> Written {
        let mut found = Written::default();
        for body in self.mir.bodies() {
            let values = self.bodies.get(&body.owner);
            let locals = values.into_iter().flat_map(|own| &own.locals);
            for (value, decl) in locals.zip(body.locals) {
                if self.sets.is_written(value.itself) {
                    found.own.insert(decl.ty);
                }
                if self.sets.is_written(value.held) {
                    found.held.insert(decl.ty);
                }
            }
        }
        found
    }

    /// Mark in the function of `call` what is marked at it; whether that was anything new.
    fn enter_call(&mut self, call: &Call) -> bool {
        let mut changed = false;
        for (inside, own) in &call.values {
            changed |= self.sets.is_written(*own) && self.sets.mark(*inside);
        }
        changed
    }

    /// Do at `call` what its function does; whether that was anything new.
    fn settle_call(&mut self, call: &Call) -> bool {
        let mut changed = false;
        // The first of the call's own values for each group inside.
        let mut seen: Vec<(usize, usize)> = Vec::new();
        for (inside, own) in &call.values {
            let group = self.sets.find(*inside);
            changed |= self.sets.is_written(group) && self.sets.mark(*own);
            if let Some((_, first)) = seen.iter().find(|(known, _)| *known == group) {
                changed |= self.sets.join(*first, *own);
            } else {
                seen.push((group, *own));
            }
        }
        changed
    }

    /// `one` may be the same value as `other`.
    fn same(&mut self, one: Value, other: Value) {
        self.sets.join(one.itself, other.itself);
        self.sets.join(one.held, other.held);
    }

    /// `holder` may hold `value`.
    fn holds(&mut self, holder: Value, value: Value) {
        self.sets.join(holder.held, value.itself);
        self.sets.join(holder.held, value.held);
    }

    /// The global `global`.
    fn global(&self, global: u32) -> Option<Value> {
        self.globals.get(usize::try_from(global).ok()?).copied()
    }

    /// What the body `owner` returns.
    fn returned(&self, owner: BodyOwner) -> Option<Value> {
        self.bodies.get(&owner).map(|own| own.returned)
    }

    /// The local `local` of `body`, when an object can be in it or in what it holds.
    fn local(&self, body: MirBody<'_>, local: LocalId) -> Option<Value> {
        let decl = body.local_decl(local)?;
        let values = &self.bodies.get(&body.owner)?.locals;
        let value = *values.get(local.index())?;
        may_hold_object(self.mir, decl.ty).then_some(value)
    }

    /// The local or the global that `place` is, or is in.
    fn root(&mut self, body: MirBody<'_>, place: &Place) -> Option<Value> {
        let root = match place {
            Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. } => self.local(body, *local),
            Place::Global { base, .. } => self.global(*base),
        }?;
        self.read_method(body, place, root);
        Some(root)
    }

    /// Join `value` with what is at `place`.
    fn at(&mut self, body: MirBody<'_>, place: &Place, value: Value) {
        let Some(root) = self.root(body, place) else {
            return;
        };
        if matches!(place, Place::Local(_)) {
            self.same(root, value);
        } else {
            self.holds(root, value);
        }
    }

    /// Join `value` with what `operand` reads.
    fn read(&mut self, body: MirBody<'_>, operand: &Operand, value: Value) {
        if let Some(place) = operand.place() {
            self.at(body, place, value);
        }
    }

    /// The value `operand` reads, when an object can be in it; a new one that is what is
    /// there where it is not in a local.
    fn value_of(&mut self, body: MirBody<'_>, operand: &Operand) -> Option<Value> {
        let place = operand.place()?;
        if let Place::Local(local) = place {
            return self.local(body, *local);
        }
        let value = self.sets.value();
        self.at(body, place, value);
        Some(value)
    }

    /// `holder` may hold what `operand` reads.
    fn holds_read(&mut self, body: MirBody<'_>, operand: &Operand, holder: Value) {
        self.join_read(body, operand, holder.held);
    }

    /// Put what `operand` reads, and what that holds, in the set of `member`.
    fn join_read(&mut self, body: MirBody<'_>, operand: &Operand, member: usize) {
        let Some(place) = operand.place() else {
            return;
        };
        let Some(root) = self.root(body, place) else {
            return;
        };
        if matches!(place, Place::Local(_)) {
            self.sets.join(member, root.itself);
        }
        self.sets.join(member, root.held);
    }

    /// Follow the values one block moves.
    fn block(&mut self, body: MirBody<'_>, block: &BasicBlock) {
        if let Some(
            Terminator::Call {
                unwind: Some(handler),
                ..
            }
            | Terminator::Await {
                unwind: Some(handler),
                ..
            },
        ) = &block.terminator
            && let Some(caught) = handler
                .exception_local
                .and_then(|own| self.local(body, own))
        {
            self.same(caught, self.thrown);
        }
        for statement in &block.statements {
            self.statement(body, statement);
        }
        match &block.terminator {
            Some(Terminator::Call {
                callee, args, dest, ..
            }) => {
                self.call(body, callee, args, self.local(body, *dest));
            }
            Some(Terminator::Return(returned)) => {
                if let Some(result) = self.returned(body.owner) {
                    self.read(body, returned, result);
                }
            }
            Some(Terminator::Await {
                future: operand,
                dest,
                ..
            }) => {
                if let Some(settled) = self.local(body, *dest) {
                    self.read(body, operand, settled);
                    self.holds_read(body, operand, settled);
                }
            }
            Some(Terminator::Throw(thrown)) => self.read(body, thrown, self.thrown),
            _ => {}
        }
    }

    /// Follow the values `statement` moves.
    fn statement(&mut self, body: MirBody<'_>, statement: &Statement) {
        match statement {
            Statement::Assign { dest, value } => {
                self.operation(body, value, self.local(body, *dest));
            }
            Statement::AssignPlace { place, value } => {
                if let Place::Field { base, .. } | Place::Index { base, .. } = place {
                    self.write_entry(body, *base);
                    if class_with_a_text_key(self.mir, body.locals, place)
                        && let Some(changed) = self.local(body, *base)
                    {
                        self.at_text_keys.push(changed.itself);
                    }
                }
                let root = self.root(body, place);
                let (Rvalue::Use(stored) | Rvalue::StoreBack(stored)) = value else {
                    self.anything(body, value, root);
                    return;
                };
                if let Some(local) = stored.local().and_then(|own| self.local(body, own)) {
                    self.at(body, place, local);
                } else if let (Place::Field { .. } | Place::Index { .. }, Some(holder)) =
                    (place, root)
                {
                    self.holds_read(body, stored, holder);
                }
            }
            Statement::DictEntryUpdate {
                base,
                current,
                value,
                ..
            } => {
                self.write_entry(body, *base);
                let dictionary = self.local(body, *base);
                if let (Some(holder), Some(entry)) = (dictionary, self.local(body, *current)) {
                    self.holds(holder, entry);
                }
                self.anything(body, value, dictionary);
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// The property of `base` at a key is written, at the type `base` gives it.
    fn write_entry(&mut self, body: MirBody<'_>, base: LocalId) {
        let types = &self.mir.types;
        let is_typed = body.local_decl(base).is_some_and(|decl| {
            let mut arms = receiver_types(types, decl.ty).into_iter();
            !arms.any(|arm| is_untyped_object(self.mir, arm))
        });
        if self.writers == Writers::Every || !is_typed {
            self.write(body, base);
        }
    }

    /// A property of `base` is written.
    fn write(&mut self, body: MirBody<'_>, base: LocalId) {
        let is_record = |ty| matches!(self.mir.types.get(ty), Some(Type::Class { .. }));
        if body.local_decl(base).is_none_or(|decl| is_record(decl.ty)) {
            return;
        }
        if let Some(changed) = self.local(body, base) {
            self.sets.mark(changed.itself);
        }
    }

    /// Follow the values `value` moves; its result goes to `dest`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation not named here may do anything with its operands"
    )]
    fn operation(&mut self, body: MirBody<'_>, value: &Rvalue, dest: Option<Value>) {
        match value {
            Rvalue::Use(operand)
            | Rvalue::StoreBack(operand)
            | Rvalue::UnknownCast { value: operand, .. } => {
                if let Some(result) = dest {
                    self.read(body, operand, result);
                }
            }
            Rvalue::List(_)
            | Rvalue::Set(_)
            | Rvalue::Dict(_)
            | Rvalue::Tuple(_)
            | Rvalue::Struct { .. } => {
                if let Some(holder) = dest {
                    value.reads(|operand| self.holds_read(body, operand, holder));
                }
            }
            Rvalue::GlobalGet { global } => {
                if let (Some(slot), Some(result)) = (self.global(*global), dest) {
                    self.same(slot, result);
                }
            }
            Rvalue::GlobalSet {
                global,
                value: stored,
            } => {
                if let Some(slot) = self.global(*global) {
                    self.read(body, stored, slot);
                }
            }
            Rvalue::Closure { id, captures } => {
                let Some(closure) = self.mir.closure(*id) else {
                    return;
                };
                let inside = closure.as_mir_body();
                for (capture, operand) in closure.captures.iter().zip(captures) {
                    let target = capture.target_local;
                    if let Some(captured) = target.and_then(|own| self.local(inside, own)) {
                        self.read(body, operand, captured);
                    }
                }
                if let Some(function) = dest {
                    for param in &closure.params {
                        if let Some(part) = self.local(inside, *param) {
                            self.holds(function, part);
                        }
                    }
                    if let Some(result) = self.returned(inside.owner) {
                        self.holds(function, result);
                    }
                }
            }
            Rvalue::DictAssign {
                target, sources, ..
            } => {
                // What one typed dictionary has is what another of its type may have.
                let of = |own| smelt_mir::int_bools::operand_ty(self.mir, body, own);
                let is_same = of(target).is_some_and(|ty| is_property_dictionary(self.mir, ty))
                    && sources.iter().all(|source| of(source) == of(target));
                if let Some(changed) = target.local()
                    && !(is_same && self.writers == Writers::Untyped)
                {
                    self.write(body, changed);
                }
                self.anything(body, value, dest);
            }
            Rvalue::ReflectSet { target, .. }
            | Rvalue::ReflectDefine { target, .. }
            | Rvalue::DefineProperties { target, .. } => {
                if let Some(changed) = target.local() {
                    self.write(body, changed);
                }
                self.anything(body, value, dest);
            }
            other => self.anything(body, other, dest),
        }
    }

    /// `value` may do anything with its operands and give any of them to `dest`.
    fn anything(&mut self, body: MirBody<'_>, value: &Rvalue, dest: Option<Value>) {
        let mut operands = Vec::new();
        value.reads(|operand| operands.push(operand));
        let changes = value.mutated_receiver().is_some();
        self.one_group(body, &operands, dest, changes);
    }

    /// Put all that `operands` and `dest` are and hold in one group. Operands that
    /// nothing is made of, changed or called with stay as they are.
    fn one_group(
        &mut self,
        body: MirBody<'_>,
        operands: &[&Operand],
        dest: Option<Value>,
        changes: bool,
    ) {
        // One read off an object, as in `items.forEach(ops.mark)`, is no local.
        let calls = operands.iter().any(|operand| {
            operand.place().is_some_and(|place| {
                crate::place_types::place_ty(self.mir, body.locals, place)
                    .is_none_or(|ty| may_be_function(self.mir, ty))
            })
        });
        if dest.is_none() && !changes && !calls {
            return;
        }
        let first = || operands.iter().find_map(|own| self.value_of(body, own));
        let Some(all) = dest.or_else(first) else {
            return;
        };
        self.sets.join(all.itself, all.held);
        for operand in operands {
            self.join_read(body, operand, all.held);
        }
    }

    /// Follow the values a call moves.
    fn call(&mut self, body: MirBody<'_>, callee: &Callee, args: &[Operand], dest: Option<Value>) {
        match callee {
            Callee::Static(function, _) | Callee::BaseInit(function) => {
                let Some(target) = self.mir.function(*function) else {
                    return;
                };
                let inside = target.as_mir_body();
                let mut pairs = Vec::new();
                for (param, arg) in target.params.iter().zip(args) {
                    if let Some(taken) = self.local(inside, *param)
                        && let Some(given) = self.value_of(body, arg)
                    {
                        pairs.push((taken, given));
                    }
                }
                pairs.extend(self.returned(inside.owner).zip(dest));
                let both = |(within, own): (Value, Value)| {
                    [(within.itself, own.itself), (within.held, own.held)]
                };
                let values = pairs.into_iter().flat_map(both).collect();
                self.calls.push(Call { values });
            }
            // What is called holds its parameters and its result.
            Callee::Indirect(value) => {
                let place = value.place();
                let Some(function) = place.and_then(|own| self.root(body, own)) else {
                    return;
                };
                for arg in args {
                    self.holds_read(body, arg, function);
                }
                if let Some(result) = dest {
                    self.holds(function, result);
                }
            }
            Callee::Op(value, _) => self.operation(body, value, dest),
            Callee::Builtin(_) => {
                let operands: Vec<&Operand> = args.iter().collect();
                self.one_group(body, &operands, dest, false);
            }
        }
    }
}

/// Whether a value of type `ty` can be a function: one, or a choice with one.
fn may_be_function(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Function(_)) => true,
        Some(kind @ (Type::Union(_) | Type::Optional(..))) => {
            kind.children().any(|child| may_be_function(mir, child))
        }
        _ => false,
    }
}

/// Whether a value of type `ty` can be an object with properties, or lead to one.
fn may_hold_object(mir: &Mir, ty: TypeId) -> bool {
    mir.types.holds(ty, |kind| {
        matches!(
            kind,
            Type::Unknown
                | Type::PyValue
                | Type::TypeParam { .. }
                | Type::Class { .. }
                | Type::Dict(..)
                | Type::Function(_)
        )
    })
}
