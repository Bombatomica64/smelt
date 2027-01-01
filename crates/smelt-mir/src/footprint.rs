//! What the code of a function or a closure does that other code could tell.
//!
//! Two pieces of code can take turns, item by item, where the source runs the one
//! to its end and then the other, if neither can tell. [`Footprint`] says what that
//! takes: the kinds of storage a piece reads and writes, and whether it does
//! anything that can be seen from outside, or that stops the other piece: it
//! prints, throws, waits, draws a random number, or may never end.
//!
//! # What is counted
//!
//! The kinds ([`Cells`]) are coarse: the buffers of all lists are one kind, those
//! of all maps, sets and records keyed by name another, and a field of an object is
//! told apart by its name alone. So two pieces that only share the kind are taken
//! to share the storage. The variables that closures share are not counted here:
//! a closure's captures name them ([`crate::list_chains`]).
//!
//! # What is known
//!
//! An allowlist: an operation that is not named in [`Footprints::value`] may do
//! anything ([`Footprint::anything`]). One that is named
//!
//! * runs no program code: a getter, a `valueOf` and a `toString` are ruled out by
//!   the types of the operands, or by the program having no getter at all;
//! * does not throw. A throw is not rare in itself, but a piece that throws has
//!   to be the only one that does anything, which [`Footprint::is_quiet`] is asked.
//!
//! A static call is as its callee does, and a list method as its callback does. A
//! function that comes to call itself, and a loop, may not end.

#![expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use smelt_hir::{Language, PrimitiveCastOp, Symbol, Type, TypeId, type_normalize};

use crate::getters::makes_erased_getters;
use crate::list_escape::overridable_methods;
use crate::opt::{Effects, capture_types};
use crate::stored_fields::StoredFields;
use crate::{
    BasicBlock, BodyOwner, BuiltinFn, Callee, ClosureId, IndexBounds, LocalId, LocalInit, Mir,
    MirBody, Operand, Place, Rvalue, Statement, Terminator,
};

/// Kinds of storage that code outside a piece of code can reach too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Cells {
    /// Any storage at all.
    any: bool,
    /// The buffer of a list.
    lists: bool,
    /// The entries of a map, a set or a record keyed by name.
    entries: bool,
    /// The fields of objects, by name.
    fields: HashSet<Symbol>,
}

impl Cells {
    /// Whether there are none.
    pub(crate) fn is_empty(&self) -> bool {
        !self.any && !self.lists && !self.entries && self.fields.is_empty()
    }

    /// Whether something may be in both.
    pub(crate) fn meet(&self, other: &Self) -> bool {
        (self.any && !other.is_empty())
            || (other.any && !self.is_empty())
            || (self.lists && other.lists)
            || (self.entries && other.entries)
            || !self.fields.is_disjoint(&other.fields)
    }

    /// Adds those of `other`.
    fn add(&mut self, other: &Self) {
        self.any |= other.any;
        self.lists |= other.lists;
        self.entries |= other.entries;
        self.fields.extend(other.fields.iter().copied());
    }

    /// Any list.
    fn of_lists() -> Self {
        Self {
            lists: true,
            ..Self::default()
        }
    }

    /// Any map, set or record keyed by name.
    fn of_entries() -> Self {
        Self {
            entries: true,
            ..Self::default()
        }
    }

    /// The field `name` of any object.
    fn of_field(name: Symbol) -> Self {
        Self {
            fields: HashSet::from([name]),
            ..Self::default()
        }
    }
}

/// What a piece of code does that other code could tell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Footprint {
    /// What it reads.
    pub(crate) reads: Cells,
    /// What it writes.
    pub(crate) writes: Cells,
    /// Whether it does anything else that shows, or may not come to its end.
    shows: bool,
}

impl Footprint {
    /// Code of which nothing is known.
    pub(crate) fn anything() -> Self {
        let any = Cells {
            any: true,
            ..Cells::default()
        };
        Self {
            reads: any.clone(),
            writes: any,
            shows: true,
        }
    }

    /// Code that reads and writes the fields, and does more that shows if `shows`.
    #[cfg(test)]
    pub(crate) fn of_fields(reads: Vec<Symbol>, writes: Vec<Symbol>, shows: bool) -> Self {
        let fields = |names: Vec<Symbol>| Cells {
            fields: names.into_iter().collect(),
            ..Cells::default()
        };
        Self {
            reads: fields(reads),
            writes: fields(writes),
            shows,
        }
    }

    /// Whether nobody can tell that the code ran, and it ends.
    pub(crate) fn is_quiet(&self) -> bool {
        !self.shows && self.writes.is_empty()
    }

    /// Adds what `other` does.
    pub(crate) fn add(&mut self, other: &Self) {
        self.reads.add(&other.reads);
        self.writes.add(&other.writes);
        self.shows |= other.shows;
    }

    /// Code that only reads `cells`.
    fn reading(cells: Cells) -> Self {
        Self {
            reads: cells,
            ..Self::default()
        }
    }

    /// Code that only writes `cells`.
    fn writing(cells: Cells) -> Self {
        Self {
            writes: cells,
            ..Self::default()
        }
    }

    /// Code that prints or throws, or may not end.
    fn showing() -> Self {
        Self {
            shows: true,
            ..Self::default()
        }
    }
}

/// The footprints of the code of one program.
pub(crate) struct Footprints<'a> {
    /// The program.
    mir: &'a Mir,
    /// The types of the captures, by closure.
    captures: Vec<Vec<TypeId>>,
    /// The fields that are only places in their object.
    fields: StoredFields,
    /// The functions a call may reach another one than.
    overridable: HashSet<usize>,
    /// Whether an object without a declared class may have a getter.
    has_getters: bool,
    /// The bodies asked for. One that is still worked out may do anything.
    known: RefCell<HashMap<BodyOwner, Footprint>>,
}

impl<'a> Footprints<'a> {
    /// What the code of `mir` does, worked out as it is asked.
    pub(crate) fn of(mir: &'a Mir) -> Self {
        Self {
            mir,
            captures: capture_types(&mir.closures),
            fields: StoredFields::of(&mir.classes, &mir.interfaces, &mir.accessor_fields),
            overridable: overridable_methods(mir),
            has_getters: makes_erased_getters(mir),
            known: RefCell::new(HashMap::new()),
        }
    }

    /// What a call of the closure `id` does.
    pub(crate) fn closure(&self, id: ClosureId) -> Footprint {
        match self.mir.closure(id) {
            Some(closure) if !closure.is_async && !closure.is_generator => {
                self.body(closure.as_mir_body())
            }
            _ => Footprint::anything(),
        }
    }

    /// What one run of `body` does.
    fn body(&self, body: MirBody<'a>) -> Footprint {
        if let Some(known) = self.known.borrow().get(&body.owner) {
            return known.clone();
        }
        self.known
            .borrow_mut()
            .insert(body.owner, Footprint::anything());
        let mut found = Footprint::default();
        for block in body.blocks {
            found.add(&self.block(body, block));
        }
        if has_loop(body) {
            found.add(&Footprint::showing());
        }
        self.known.borrow_mut().insert(body.owner, found.clone());
        found
    }

    /// What the statements and the terminator of `block` do, a return aside.
    pub(crate) fn block(&self, body: MirBody<'a>, block: &'a BasicBlock) -> Footprint {
        let mut found = Footprint::default();
        for statement in &block.statements {
            found.add(&self.statement(body, statement));
        }
        if let Some(terminator) = &block.terminator {
            found.add(&self.terminator(body, terminator));
        }
        found
    }

    /// What `statement` does.
    fn statement(&self, body: MirBody<'a>, statement: &'a Statement) -> Footprint {
        match statement {
            Statement::StorageLive(_) => Footprint::default(),
            Statement::Assign { dest, value } => self.value(body, Some(*dest), value),
            Statement::AssignPlace { place, value } => {
                let dest = match place {
                    Place::Local(local) => Some(*local),
                    Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => None,
                };
                let mut found = self.value(body, dest, value);
                found.add(&self.stored(body, place));
                found
            }
            Statement::DictEntryUpdate { .. } => Footprint::anything(),
        }
    }

    /// What a store into `place` does.
    fn stored(&self, body: MirBody<'a>, place: &Place) -> Footprint {
        match place {
            Place::Local(_) => Footprint::default(),
            Place::Field { base, field } if self.is_place(body, *base, *field) => {
                Footprint::writing(Cells::of_field(*field))
            }
            Place::Index { base, .. } if self.is_list(body, *base) => {
                Footprint::writing(Cells::of_lists())
            }
            Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                Footprint::anything()
            }
        }
    }

    /// What `terminator` does before the code goes on elsewhere.
    fn terminator(&self, body: MirBody<'a>, terminator: &'a Terminator) -> Footprint {
        let mut found = Footprint::default();
        terminator.reads(|operand| found.add(&self.operand(body, operand)));
        match terminator {
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Return(_) => {}
            Terminator::Throw(_) => found.add(&Footprint::showing()),
            Terminator::Await { .. } => return Footprint::anything(),
            Terminator::Call {
                callee,
                dest,
                unwind,
                ..
            } => {
                found.add(&self.callee(body, callee, *dest));
                if unwind.is_some() {
                    found.add(&Footprint::showing());
                }
            }
        }
        found
    }

    /// What calling `callee` does.
    fn callee(&self, body: MirBody<'a>, callee: &'a Callee, dest: LocalId) -> Footprint {
        match callee {
            Callee::Static(id, _) => match self.mir.function(*id) {
                Some(function)
                    if !function.is_async
                        && !function.is_generator
                        && !self.overridable.contains(&id.index()) =>
                {
                    self.body(function.as_mir_body())
                }
                _ => Footprint::anything(),
            },
            // It may show the whole of any object it is given.
            Callee::Builtin(BuiltinFn::ConsoleLog { .. }) if !self.has_getters => {
                let mut found = Footprint::showing();
                found.add(&Footprint::reading(Footprint::anything().reads));
                found
            }
            Callee::Op(value, _) => {
                let mut found = self.value(body, Some(dest), value);
                found.add(&Footprint::showing());
                found
            }
            Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => Footprint::anything(),
        }
    }

    /// What working out `value` for `dest` does.
    fn value(&self, body: MirBody<'a>, dest: Option<LocalId>, value: &'a Rvalue) -> Footprint {
        let mut found = Footprint::default();
        value.reads(|operand| found.add(&self.operand(body, operand)));
        found.add(&self.operation(body, dest, value));
        found
    }

    /// What the operation of `value` does with what it is given.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an allowlist: an operation that is not named may do anything"
    )]
    fn operation(&self, body: MirBody<'a>, dest: Option<LocalId>, value: &'a Rvalue) -> Footprint {
        if value.is_fallible() {
            return Footprint::anything();
        }
        let effects = Effects::of_body(self.mir, body, &self.captures, &self.fields);
        let only_scalars = || {
            let mut all = true;
            value.reads(|operand| all &= self.is_scalar(body, operand));
            all
        };
        match value {
            // What it reads is told by its operand. Between two types the value is
            // converted, which a scalar takes without a complaint.
            Rvalue::Use(operand) => {
                let slot = dest
                    .and_then(|local| body.local_decl(local))
                    .map(|it| it.ty);
                let names_one = |ty| matches!(self.mir.types.get(ty), Some(Type::Variants(_)));
                if slot == self.operand_type(body, operand)
                    || (self.is_scalar(body, operand) && !slot.is_some_and(names_one))
                {
                    Footprint::default()
                } else {
                    Footprint::anything()
                }
            }
            Rvalue::ListCallback { list, callback, .. } => self.walk(body, list, callback, &[]),
            Rvalue::ListReduce {
                list,
                initial,
                callback,
                ..
            } => self.walk(body, list, callback, initial.as_slice()),
            Rvalue::Len { operand } | Rvalue::IsEmpty { operand, .. } => {
                match self.type_of(body, operand) {
                    Some(Type::String) => Footprint::default(),
                    Some(Type::List(_) | Type::Tuple(_)) => Footprint::reading(Cells::of_lists()),
                    Some(Type::Set(_) | Type::JsMap(..)) => Footprint::reading(Cells::of_entries()),
                    _ => Footprint::anything(),
                }
            }
            Rvalue::ListContains { list, item }
            | Rvalue::ListSearch { list, item, .. }
            | Rvalue::StringJoin {
                items: list,
                separator: item,
            } if self.is_typescript(&effects)
                && self.holds_scalars(body, list)
                && self.is_scalar(body, item) =>
            {
                Footprint::reading(Cells::of_lists())
            }
            Rvalue::ListSlice { list, start, end }
                if self.type_is(body, list, |ty| matches!(ty, Type::List(_)))
                    && [start, end]
                        .into_iter()
                        .flatten()
                        .all(|bound| self.is_scalar(body, bound)) =>
            {
                Footprint::reading(Cells::of_lists())
            }
            Rvalue::SetContains { set, item }
                if self.type_is(body, set, |ty| matches!(ty, Type::Set(_)))
                    && self.is_scalar(body, item) =>
            {
                Footprint::reading(Cells::of_entries())
            }
            Rvalue::DictContainsKey { dict, key, .. }
            | Rvalue::DictGet {
                dict,
                key,
                default: None,
            } if self.is_typescript(&effects)
                && self.is_scalar(body, key)
                && self.type_is(body, dict, |ty| {
                    matches!(ty, Type::JsMap(..))
                        || (matches!(ty, Type::Dict(..)) && !self.has_getters)
                }) =>
            {
                Footprint::reading(Cells::of_entries())
            }
            Rvalue::ListPush { list, .. }
                if self.type_is(body, list, |ty| matches!(ty, Type::List(_))) =>
            {
                Footprint::writing(Cells::of_lists())
            }
            Rvalue::OptionalCoalesce { .. }
            | Rvalue::OptionalDefault { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::TypeofValue { .. } => Footprint::default(),
            Rvalue::StringCase { .. }
            | Rvalue::StringTrim { .. }
            | Rvalue::StringAffix { .. }
            | Rvalue::StringSearch { .. }
            | Rvalue::StringContains { .. }
            | Rvalue::StringCharAt { .. }
            | Rvalue::StringCharCodeAt { .. }
            | Rvalue::StringCodePointAt { .. }
            | Rvalue::StringSlice { .. }
            | Rvalue::StringSplit { .. }
            | Rvalue::StringChars { .. }
            | Rvalue::NumericAbs { .. }
            | Rvalue::NumericRound { .. }
            | Rvalue::NumericExtrema { .. }
            | Rvalue::NumericHypot { .. }
            | Rvalue::NumericPredicate { .. }
            | Rvalue::NumericUnaryFunc { .. }
            | Rvalue::NumericPow { .. }
            | Rvalue::NumericAtan2 { .. }
            | Rvalue::Binary { .. }
            | Rvalue::Unary { .. }
                if self.is_typescript(&effects) && only_scalars() =>
            {
                Footprint::default()
            }
            Rvalue::PrimitiveCast { op, .. }
                if self.is_typescript(&effects)
                    && (*op == PrimitiveCastOp::ToBool || only_scalars()) =>
            {
                Footprint::default()
            }
            Rvalue::Dict(entries)
                if dest.is_some_and(|local| self.fills_record(body, local, entries)) =>
            {
                Footprint::default()
            }
            Rvalue::ListCopy { .. } | Rvalue::ListConcat { .. } | Rvalue::ListToSet { .. }
                if dest.is_some_and(|local| effects.none(local, value)) =>
            {
                Footprint::reading(Cells::of_lists())
            }
            // What it is given is all it reads.
            _ if dest.is_some_and(|local| effects.none(local, value)) => Footprint::default(),
            _ => Footprint::anything(),
        }
    }

    /// What a list method does that calls `callback` for the elements of `list`.
    fn walk(
        &self,
        body: MirBody<'a>,
        list: &Operand,
        callback: &Operand,
        others: &[Operand],
    ) -> Footprint {
        let Some(id) = callback.local().and_then(|local| closure_in(body, local)) else {
            return Footprint::anything();
        };
        if !self.type_is(body, list, |ty| matches!(ty, Type::List(_)))
            || !others.iter().all(|other| self.is_scalar(body, other))
        {
            return Footprint::anything();
        }
        let mut found = self.closure(id);
        found.add(&Footprint::reading(Cells::of_lists()));
        found
    }

    /// What reading `operand` does.
    fn operand(&self, body: MirBody<'a>, operand: &Operand) -> Footprint {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return Footprint::default();
        };
        let base_type = |base: LocalId| {
            let decl = body.local_decl(base)?;
            matches!(decl.init, LocalInit::Definite).then(|| self.mir.types.get(decl.ty))?
        };
        match place {
            // One that is not bound yet throws.
            Place::Local(local) if base_type(*local).is_some() => Footprint::default(),
            Place::Field { base, field }
                if base_type(*base).is_some() && self.is_place(body, *base, *field) =>
            {
                Footprint::reading(Cells::of_field(*field))
            }
            Place::Index {
                base,
                index,
                bounds,
                ..
            } if self.is_scalar(body, index) => match (base_type(*base), bounds) {
                (Some(Type::List(_)), IndexBounds::ProvenInBounds) => {
                    Footprint::reading(Cells::of_lists())
                }
                // Past the end it answers `undefined`, which a slot for an object
                // cannot hold.
                (Some(Type::List(item)), IndexBounds::Total)
                    if matches!(
                        self.mir.types.get(*item),
                        Some(Type::Float | Type::String | Type::Bool | Type::Optional(..))
                    ) && !self.is_python(body) =>
                {
                    Footprint::reading(Cells::of_lists())
                }
                (Some(Type::String), IndexBounds::Total) if !self.is_python(body) => {
                    Footprint::default()
                }
                (Some(Type::Dict(_, item)), IndexBounds::Total)
                    if matches!(
                        self.mir.types.get(*item),
                        Some(Type::Float | Type::String | Type::Bool | Type::Optional(..))
                    ) && !self.has_getters
                        && !self.is_python(body) =>
                {
                    Footprint::reading(Cells::of_entries())
                }
                _ => Footprint::anything(),
            },
            // A part of a tuple never moves, but the tuple may be a list's buffer.
            Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                Footprint::anything()
            }
        }
    }

    /// Whether `entries` fill a record of the interface `dest` has, each field
    /// with a value of the field's own type.
    fn fills_record(
        &self,
        body: MirBody<'a>,
        dest: LocalId,
        entries: &[(Operand, Operand)],
    ) -> bool {
        let Some(Type::Class { name, args }) = body
            .local_decl(dest)
            .and_then(|decl| self.mir.types.get(decl.ty))
        else {
            return false;
        };
        let Some(interface) = self.mir.interfaces.iter().find(|it| it.name == *name) else {
            return false;
        };
        args.is_empty()
            && entries.iter().all(|(key, value)| {
                let Operand::Const(crate::Constant::String(key)) = key else {
                    return false;
                };
                let mut fields = interface.fields.iter();
                let field = fields.find(|field| self.mir.symbols.get(field.name) == Some(key));
                field.is_some_and(|field| {
                    let (slot, ..) = type_normalize::peel_optional(&self.mir.types, field.ty);
                    self.operand_type(body, value)
                        .is_some_and(|ty| ty == slot || ty == field.ty)
                        || matches!(value, Operand::Const(_))
                })
            })
    }

    /// Whether `body` is Python's.
    fn is_python(&self, body: MirBody<'a>) -> bool {
        let effects = Effects::of_body(self.mir, body, &self.captures, &self.fields);
        !self.is_typescript(&effects)
    }

    /// Whether the code `effects` speaks of is TypeScript's.
    fn is_typescript(&self, effects: &Effects<'_>) -> bool {
        effects.language == Language::TypeScript
    }

    /// Whether `base.field` is only a place in the object.
    fn is_place(&self, body: MirBody<'a>, base: LocalId, field: Symbol) -> bool {
        body.local_decl(base)
            .is_some_and(|decl| self.fields.are_places(&self.mir.types, decl.ty, field))
    }

    /// Whether `local` is a list.
    fn is_list(&self, body: MirBody<'a>, local: LocalId) -> bool {
        body.local_decl(local)
            .is_some_and(|decl| matches!(self.mir.types.get(decl.ty), Some(Type::List(_))))
    }

    /// Whether `operand` is a list of scalars.
    fn holds_scalars(&self, body: MirBody<'a>, operand: &Operand) -> bool {
        self.type_is(
            body,
            operand,
            |ty| matches!(ty, Type::List(item) if self.mir.types.get(*item).is_some_and(is_scalar)),
        )
    }

    /// Whether the type of `operand` is as `wanted` says.
    fn type_is(
        &self,
        body: MirBody<'a>,
        operand: &Operand,
        wanted: impl Fn(&Type) -> bool,
    ) -> bool {
        self.type_of(body, operand).is_some_and(wanted)
    }

    /// Whether `operand` is a number, a string or a boolean, on which no operator
    /// of JavaScript throws or runs program code.
    fn is_scalar(&self, body: MirBody<'a>, operand: &Operand) -> bool {
        if matches!(operand, Operand::Const(_)) {
            return Effects::of_body(self.mir, body, &self.captures, &self.fields)
                .is_js_scalar(operand);
        }
        self.type_is(body, operand, is_scalar)
    }

    /// The type of `operand`.
    fn type_of(&self, body: MirBody<'a>, operand: &Operand) -> Option<&'a Type> {
        self.mir.types.get(self.operand_type(body, operand)?)
    }

    /// The type of the value `operand` reads; `None` for a constant.
    fn operand_type(&self, body: MirBody<'a>, operand: &Operand) -> Option<TypeId> {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return None;
        };
        let type_of = |local: LocalId| body.local_decl(local).map(|decl| decl.ty);
        match place {
            Place::Local(local) => type_of(*local),
            Place::Field { base, field } => {
                let Some(Type::Class { name, args }) = self.mir.types.get(type_of(*base)?) else {
                    return None;
                };
                let classes = self.mir.classes.iter().map(|it| (it.name, &it.fields));
                let interfaces = self.mir.interfaces.iter().map(|it| (it.name, &it.fields));
                let mut owners = classes.chain(interfaces).filter(|(owner, _)| owner == name);
                let (_, fields) = owners.next()?;
                args.is_empty().then_some(())?;
                let found = fields.iter().find(|it| it.name == *field)?;
                (!found.optional).then_some(found.ty)
            }
            Place::Index { base, .. } => match self.mir.types.get(type_of(*base)?)? {
                Type::List(item) | Type::Dict(_, item) => Some(*item),
                Type::String => type_of(*base),
                _ => None,
            },
            Place::Global { .. } => None,
        }
    }
}

/// Whether `ty` is a number, a string or a boolean of JavaScript.
const fn is_scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Bool | Type::Int | Type::Float | Type::FixedInt(_) | Type::Variants(_) | Type::String
    )
}

/// The closure that `local` of `body` holds, if it is given one value, a closure.
pub(crate) fn closure_in(body: MirBody<'_>, local: LocalId) -> Option<ClosureId> {
    let mut found = None;
    for block in body.blocks {
        for statement in &block.statements {
            if statement.defs() != Some(local) {
                continue;
            }
            let Some(Rvalue::Closure { id, .. }) = statement.value() else {
                return None;
            };
            if found.replace(*id).is_some() {
                return None;
            }
        }
        if block.terminator.as_ref().and_then(Terminator::defs) == Some(local) {
            return None;
        }
    }
    found
}

/// Whether the blocks of `body` that run may run again.
fn has_loop(body: MirBody<'_>) -> bool {
    let positions = body.positions();
    // Blocks are taken away once all that lead to them are; a cycle stays.
    let edges = |at: usize| {
        let terminator = body
            .blocks
            .get(at)
            .and_then(|block| block.terminator.as_ref());
        let targets = terminator.map(Terminator::successors).unwrap_or_default();
        targets
            .into_iter()
            .filter_map(|target| positions.get(&target).copied())
            .collect::<Vec<_>>()
    };
    let mut waiting = vec![0_usize; body.blocks.len()];
    for at in 0..body.blocks.len() {
        for target in edges(at) {
            if let Some(count) = waiting.get_mut(target) {
                *count = count.saturating_add(1);
            }
        }
    }
    let mut free: Vec<usize> = (0..waiting.len())
        .filter(|at| waiting.get(*at) == Some(&0))
        .collect();
    let mut taken = 0_usize;
    while let Some(at) = free.pop() {
        taken = taken.saturating_add(1);
        for target in edges(at) {
            if let Some(count) = waiting.get_mut(target) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    free.push(target);
                }
            }
        }
    }
    taken != body.blocks.len()
}
