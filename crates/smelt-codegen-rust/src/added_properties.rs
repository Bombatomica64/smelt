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
//! followed to wherever it is called. An operation that is not known here may do anything with its operands:
//! all it is given and all it gives become one group.
//!
//! A write through a value that has no record type marks its group. A record is named
//! when a value of its type is in a marked group, or is held by one that is.
//!
//! # Limits
//!
//! What a `catch` binds, and `this` in a method that is found by its name at run time,
//! are not joined with where they come from.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, BodyOwner, Callee, LocalId, Mir, MirBody, Operand, Place, Rvalue, Statement,
    Terminator,
};

/// The records of `mir` that code without their type may add a property to.
pub(crate) fn records(mir: &Mir) -> HashSet<Symbol> {
    let mut groups = Groups::of(mir);
    for body in mir.bodies() {
        for block in body.blocks {
            groups.block(body, block);
        }
    }
    groups.settle_calls();
    let mut found = HashSet::new();
    for body in mir.bodies() {
        for (index, decl) in body.locals.iter().enumerate() {
            let object = groups.first(body.owner) + 2 * index;
            if groups.is_written(object) {
                found.extend(crate::prepared::object_records(&mir.types, decl.ty));
            }
            if groups.is_written(object + 1) {
                let within = crate::untyped_records::records_within(mir, std::iter::once(decl.ty));
                found.extend(within);
            }
        }
    }
    found
}

/// The groups of the values of a program. A value has the number of its group, and the
/// next number is that of what it holds.
struct Groups<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The number of the first local of each function, then of each closure. The value a
    /// body returns has the number before.
    bodies: Vec<usize>,
    /// The number of the first global.
    globals: usize,
    /// The group each value was joined with; its own number where it stands for one.
    joined: Vec<usize>,
    /// Whether something was written through a value of the group, by its number.
    written: Vec<bool>,
    /// The calls of functions of the program.
    calls: Vec<Call>,
}

/// A call of a function of the program.
struct Call {
    /// Each value that goes in or out, as the function has it and as the caller does.
    values: Vec<(usize, usize)>,
}

impl<'mir> Groups<'mir> {
    /// Each value of `mir` in a group of its own.
    fn of(mir: &'mir Mir) -> Self {
        let mut bodies = Vec::new();
        let mut next = 0;
        for body in mir.bodies() {
            bodies.push(next + 2);
            next += 2 + 2 * body.locals.len();
        }
        let globals = next;
        let count = globals + 2 * mir.globals.len();
        Self {
            mir,
            bodies,
            globals,
            joined: (0..count).collect(),
            written: vec![false; count],
            calls: Vec::new(),
        }
    }

    /// The number of the first local of the body `owner`.
    fn first(&self, owner: BodyOwner) -> usize {
        let index = match owner {
            BodyOwner::Function(id) => id.index(),
            BodyOwner::Closure(id) => self.mir.functions.len() + id.index(),
        };
        self.bodies[index]
    }

    /// The group of `value`.
    fn group(&mut self, mut value: usize) -> usize {
        while self.joined[value] != value {
            self.joined[value] = self.joined[self.joined[value]];
            value = self.joined[value];
        }
        value
    }

    /// Whether something was written through a value of the group of `value`.
    fn is_written(&mut self, value: usize) -> bool {
        let group = self.group(value);
        self.written[group]
    }

    /// Put `one` and `other` in one group.
    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.group(one), self.group(other));
        self.joined[one] = other;
        self.written[other] |= self.written[one];
    }

    /// Do at each call what the function does, until no call changes what the function it
    /// is in does; then mark in each function what its callers mark.
    fn settle_calls(&mut self) {
        let calls = std::mem::take(&mut self.calls);
        while calls
            .iter()
            .fold(false, |changed, call| self.settle_call(call) || changed)
        {}
        while calls
            .iter()
            .fold(false, |changed, call| self.enter_call(call) || changed)
        {}
    }

    /// Mark in the function of `call` what is marked at it; whether that was anything new.
    fn enter_call(&mut self, call: &Call) -> bool {
        let mut changed = false;
        for (inside, own) in &call.values {
            changed |= self.is_written(*own) && self.mark(*inside);
        }
        changed
    }

    /// Mark the group of `value`; whether it was not.
    fn mark(&mut self, value: usize) -> bool {
        let group = self.group(value);
        !std::mem::replace(&mut self.written[group], true)
    }

    /// Do at `call` what its function does; whether that was anything new.
    fn settle_call(&mut self, call: &Call) -> bool {
        let mut changed = false;
        // The first of the call's own values for each group inside.
        let mut seen: Vec<(usize, usize)> = Vec::new();
        for (inside, own) in &call.values {
            let group = self.group(*inside);
            changed |= self.written[group] && self.mark(*own);
            match seen.iter().find(|(known, _)| *known == group) {
                Some((_, first)) if self.group(*first) != self.group(*own) => {
                    self.join(*first, *own);
                    changed = true;
                }
                Some(_) => {}
                None => seen.push((group, *own)),
            }
        }
        changed
    }

    /// `one` may be the same value as `other`.
    fn same(&mut self, one: usize, other: usize) {
        self.join(one, other);
        self.join(one + 1, other + 1);
    }

    /// `holder` may hold `value`.
    fn holds(&mut self, holder: usize, value: usize) {
        self.join(holder + 1, value);
        self.join(holder + 1, value + 1);
    }

    /// The number of the global `global`.
    const fn global(&self, global: u32) -> usize {
        self.globals + 2 * global as usize
    }

    /// The local `local` of `body`, when an object can be in it or in what it holds.
    fn local(&self, body: MirBody<'_>, local: LocalId) -> Option<usize> {
        let decl = body.local_decl(local)?;
        may_hold_object(self.mir, decl.ty).then(|| self.first(body.owner) + 2 * local.0 as usize)
    }

    /// Join `value` with what is at `place`.
    fn at(&mut self, body: MirBody<'_>, place: &Place, value: usize) {
        match place {
            Place::Local(local) => {
                if let Some(local) = self.local(body, *local) {
                    self.same(local, value);
                }
            }
            Place::Field { base, .. } | Place::Index { base, .. } => {
                if let Some(base) = self.local(body, *base) {
                    self.holds(base, value);
                }
            }
            Place::Global { base, .. } => self.holds(self.global(*base), value),
        }
    }

    /// Join `value` with what `operand` reads.
    fn read(&mut self, body: MirBody<'_>, operand: &Operand, value: usize) {
        if let Some(place) = operand.place() {
            self.at(body, place, value);
        }
    }

    /// The value `operand` reads, when an object can be in it; a new one that is what is
    /// there where it is not in a local.
    fn value_of(&mut self, body: MirBody<'_>, operand: &Operand) -> Option<usize> {
        let place = operand.place()?;
        if let Place::Local(local) = place {
            return self.local(body, *local);
        }
        let value = self.joined.len();
        self.joined.extend([value, value + 1]);
        self.written.extend([false; 2]);
        self.at(body, place, value);
        Some(value)
    }

    /// `holder` may hold what `operand` reads.
    fn holds_read(&mut self, body: MirBody<'_>, operand: &Operand, holder: usize) {
        self.join_read(body, operand, holder + 1);
    }

    /// Put what `operand` reads, and what that holds, in the group of `value`.
    fn join_read(&mut self, body: MirBody<'_>, operand: &Operand, value: usize) {
        let base = match operand.place() {
            Some(Place::Local(local)) => {
                let Some(local) = self.local(body, *local) else {
                    return;
                };
                self.join(value, local);
                local
            }
            Some(Place::Field { base, .. } | Place::Index { base, .. }) => {
                let Some(base) = self.local(body, *base) else {
                    return;
                };
                base
            }
            Some(Place::Global { base, .. }) => self.global(*base),
            None => return,
        };
        self.join(value, base + 1);
    }

    /// Follow the values one block moves.
    fn block(&mut self, body: MirBody<'_>, block: &BasicBlock) {
        for statement in &block.statements {
            self.statement(body, statement);
        }
        match &block.terminator {
            Some(Terminator::Call {
                callee, args, dest, ..
            }) => {
                let dest = self.local(body, *dest);
                self.call(body, callee, args, dest);
            }
            Some(Terminator::Return(returned)) => {
                self.read(body, returned, self.first(body.owner) - 2);
            }
            Some(Terminator::Await {
                future: operand,
                dest,
                ..
            }) => {
                if let Some(dest) = self.local(body, *dest) {
                    self.read(body, operand, dest);
                    self.holds_read(body, operand, dest);
                }
            }
            _ => {}
        }
    }

    /// Follow the values `statement` moves.
    fn statement(&mut self, body: MirBody<'_>, statement: &Statement) {
        match statement {
            Statement::Assign { dest, value } => {
                let dest = self.local(body, *dest);
                self.operation(body, value, dest);
            }
            Statement::AssignPlace { place, value } => {
                if let Place::Field { base, .. } | Place::Index { base, .. } = place {
                    self.write(body, *base);
                }
                if let Rvalue::Use(stored) | Rvalue::StoreBack(stored) = value {
                    if let Some(local) = stored.local().and_then(|it| self.local(body, it)) {
                        self.at(body, place, local);
                    } else if let Place::Field { base, .. } | Place::Index { base, .. } = place
                        && let Some(base) = self.local(body, *base)
                    {
                        self.holds_read(body, stored, base);
                    }
                    return;
                }
                let base = match place {
                    Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. } => {
                        self.local(body, *base)
                    }
                    Place::Global { base, .. } => Some(self.global(*base)),
                };
                self.anything(body, value, base);
            }
            Statement::DictEntryUpdate {
                base,
                current,
                value,
                ..
            } => {
                self.write(body, *base);
                let base = self.local(body, *base);
                if let (Some(base), Some(current)) = (base, self.local(body, *current)) {
                    self.holds(base, current);
                }
                self.anything(body, value, base);
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// A property of `base` is written.
    fn write(&mut self, body: MirBody<'_>, base: LocalId) {
        let is_record = |ty| matches!(self.mir.types.get(ty), Some(Type::Class { .. }));
        if body
            .local_decl(base)
            .is_some_and(|decl| !is_record(decl.ty))
        {
            if let Some(base) = self.local(body, base) {
                self.mark(base);
            }
        }
    }

    /// Follow the values `value` moves; its result goes to `dest`.
    fn operation(&mut self, body: MirBody<'_>, value: &Rvalue, dest: Option<usize>) {
        match value {
            Rvalue::Use(operand)
            | Rvalue::StoreBack(operand)
            | Rvalue::UnknownCast { value: operand, .. } => {
                if let Some(dest) = dest {
                    self.read(body, operand, dest);
                }
            }
            Rvalue::List(_)
            | Rvalue::Set(_)
            | Rvalue::Dict(_)
            | Rvalue::Tuple(_)
            | Rvalue::Struct { .. } => {
                if let Some(dest) = dest {
                    value.reads(|operand| self.holds_read(body, operand, dest));
                }
            }
            Rvalue::GlobalGet { global } => {
                if let Some(dest) = dest {
                    self.same(self.global(*global), dest);
                }
            }
            Rvalue::GlobalSet { global, value } => {
                self.read(body, value, self.global(*global));
            }
            Rvalue::Closure { id, captures } => {
                let Some(closure) = self.mir.closure(*id) else {
                    return;
                };
                let inside = closure.as_mir_body();
                for (capture, operand) in closure.captures.iter().zip(captures) {
                    let target = capture.target_local.and_then(|it| self.local(inside, it));
                    if let Some(target) = target {
                        self.read(body, operand, target);
                    }
                }
                if let Some(dest) = dest {
                    for param in &closure.params {
                        if let Some(param) = self.local(inside, *param) {
                            self.holds(dest, param);
                        }
                    }
                    self.holds(dest, self.first(inside.owner) - 2);
                }
            }
            Rvalue::DictAssign { target, .. }
            | Rvalue::ReflectSet { target, .. }
            | Rvalue::ReflectDefine { target, .. }
            | Rvalue::DefineProperties { target, .. } => {
                if let Some(target) = target.local() {
                    self.write(body, target);
                }
                self.anything(body, value, dest);
            }
            _ => self.anything(body, value, dest),
        }
    }

    /// `value` may do anything with its operands and give any of them to `dest`.
    fn anything(&mut self, body: MirBody<'_>, value: &Rvalue, dest: Option<usize>) {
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
        dest: Option<usize>,
        changes: bool,
    ) {
        let locals: Vec<LocalId> = operands.iter().filter_map(|it| it.local()).collect();
        let calls = locals.iter().any(|local| {
            body.local_decl(*local)
                .is_some_and(|decl| matches!(self.mir.types.get(decl.ty), Some(Type::Function(_))))
        });
        let first = locals.iter().find_map(|local| self.local(body, *local));
        if dest.is_none() && !changes && !calls {
            return;
        }
        let Some(all) = dest.or(first) else {
            return;
        };
        self.join(all, all + 1);
        for operand in operands {
            self.join_read(body, operand, all);
        }
    }

    /// Follow the values a call moves.
    fn call(&mut self, body: MirBody<'_>, callee: &Callee, args: &[Operand], dest: Option<usize>) {
        match callee {
            Callee::Static(function, _) | Callee::BaseInit(function) => {
                let Some(called) = self.mir.function(*function) else {
                    return;
                };
                let inside = called.as_mir_body();
                let mut values = Vec::new();
                for (param, arg) in called.params.iter().zip(args) {
                    if let Some(param) = self.local(inside, *param) {
                        values.push((param, self.value_of(body, arg)));
                    }
                }
                if let Some(dest) = dest {
                    values.push((self.first(inside.owner) - 2, Some(dest)));
                }
                let own = values
                    .iter()
                    .filter_map(|(inside, own)| Some((*inside, (*own)?)));
                let values = own.flat_map(|(inside, own)| [(inside, own), (inside + 1, own + 1)]);
                let values = values.collect();
                self.calls.push(Call { values });
            }
            // What is called holds its parameters and its result.
            Callee::Indirect(called) => {
                let place = called.place();
                let Some(function) = place.and_then(|place| match place {
                    Place::Local(local)
                    | Place::Field { base: local, .. }
                    | Place::Index { base: local, .. } => self.local(body, *local),
                    Place::Global { base, .. } => Some(self.global(*base)),
                }) else {
                    return;
                };
                for arg in args {
                    self.holds_read(body, arg, function);
                }
                if let Some(dest) = dest {
                    self.holds(function, dest);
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

/// Whether a value of type `ty` can be an object with properties, or lead to one.
fn may_hold_object(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(
            Type::Unknown
            | Type::PyValue
            | Type::TypeParam { .. }
            | Type::Class { .. }
            | Type::Dict(..)
            | Type::Function(_),
        ) => true,
        Some(kind) => kind.children().any(|child| may_hold_object(mir, child)),
        None => false,
    }
}
