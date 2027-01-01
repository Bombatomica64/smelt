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
//! The kinds ([`Cells`]) are coarse: lists are told apart by what sort of items they
//! have ([`Items`]), the entries of records
//! keyed by name another, and a field of an object is told apart by its name alone. A
//! record keyed by name may be an object with fields seen another way. So two pieces that only share the kind are taken
//! to share the storage. A variable that closures share is told apart by the body that
//! declares it. One that the code itself declares is new for each call, and not
//! counted.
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
//! A static call is as its callee does. A function that comes to call itself, and a
//! loop, may not end.

#![expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use smelt_hir::{Language, PrimitiveCastOp, Symbol, Type, TypeId, TypeInterner};

use crate::getters::makes_erased_getters;
use crate::list_borrow::{ListWrites, closure_creators};
use crate::list_escape::overridable_methods;
use crate::opt::{Effects, capture_types};
use crate::stored_fields::StoredFields;
use crate::{
    BasicBlock, BodyOwner, BuiltinFn, Callee, ClosureId, IndexBounds, LocalId, LocalInit,
    LocalKind, Mir, MirBody, NegativeIndex, Operand, Place, Rvalue, Statement, Terminator,
};

/// Kinds of storage that code outside a piece of code can reach too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Cells {
    /// Any storage at all.
    any: bool,
    /// The buffers of the lists with such items.
    lists: Items,
    /// The entries of a record keyed by name, which may be the fields of an object.
    records: bool,
    /// The fields of objects, by name.
    fields: HashSet<Symbol>,
    /// The variables that closures capture, by the body that declares them.
    variables: HashSet<Variable>,
}

/// What sort of items a list has, one bit for each that it may be. A list of one sort
/// is never a list of another: what gives a list another type copies it. A list of `any`
/// may be all of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Items(u8);

impl Items {
    /// No list.
    const NONE: Self = Self(0);
    /// Numbers.
    const NUMBERS: Self = Self(1);
    /// Strings.
    const TEXTS: Self = Self(2);
    /// Booleans.
    const TRUTHS: Self = Self(4);
    /// Objects, lists among them.
    const OBJECTS: Self = Self(8);
    /// Any of them.
    const ANY: Self = Self(15);

    /// Those of a list of the type `list`.
    fn of(types: &TypeInterner, list: Option<&Type>) -> Self {
        let Some(Type::List(item)) = list else {
            return Self::ANY;
        };
        match types.get(*item) {
            Some(Type::Int | Type::PyInt | Type::Float | Type::FixedInt(_)) => Self::NUMBERS,
            Some(Type::String | Type::PyStr | Type::Variants(_)) => Self::TEXTS,
            Some(Type::Bool) => Self::TRUTHS,
            Some(
                Type::Class { .. }
                | Type::List(_)
                | Type::Tuple(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Set(_),
            ) => Self::OBJECTS,
            _ => Self::ANY,
        }
    }
}

/// A variable, by the body that declares it.
type Variable = (BodyOwner, LocalId);

impl Cells {
    /// Whether there are none.
    pub(crate) fn is_empty(&self) -> bool {
        !self.any
            && self.lists == Items::NONE
            && !self.records
            && self.fields.is_empty()
            && self.variables.is_empty()
    }

    /// Whether something may be in both.
    pub(crate) fn meet(&self, other: &Self) -> bool {
        let has_objects = |cells: &Self| cells.records || !cells.fields.is_empty();
        (self.any && !other.is_empty())
            || (other.any && !self.is_empty())
            || (self.lists.0 & other.lists.0) != 0
            || (self.records && has_objects(other))
            || (other.records && has_objects(self))
            || !self.fields.is_disjoint(&other.fields)
            || !self.variables.is_disjoint(&other.variables)
    }

    /// Adds those of `other`.
    fn add(&mut self, other: &Self) {
        self.any |= other.any;
        self.lists.0 |= other.lists.0;
        self.records |= other.records;
        self.fields.extend(other.fields.iter().copied());
        self.variables.extend(other.variables.iter().copied());
    }

    /// Any list with such items.
    fn of_lists(items: Items) -> Self {
        Self {
            lists: items,
            ..Self::default()
        }
    }

    /// The entries of any record keyed by name.
    fn of_records() -> Self {
        Self {
            records: true,
            ..Self::default()
        }
    }

    /// The variable, if closures capture it.
    fn of_variable(variable: Option<Variable>) -> Self {
        Self {
            variables: variable.into_iter().collect(),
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
    /// Whether one may have a setter, or a getter.
    has_setters: bool,
    /// The body that makes each closure.
    creators: HashMap<BodyOwner, BodyOwner>,
    /// The variables that closures capture.
    captured: HashSet<Variable>,
    /// Which variables closures put another value in.
    writes: &'a ListWrites,
    /// The bodies asked for. One that is still worked out may do anything.
    known: RefCell<HashMap<BodyOwner, Footprint>>,
}

impl<'a> Footprints<'a> {
    /// What the code of `mir` does, worked out as it is asked. `writes` knows which
    /// variables its closures put another value in.
    pub(crate) fn of(mir: &'a Mir, writes: &'a ListWrites) -> Self {
        let creators = closure_creators(mir);
        let captures = mir.closures.iter().flat_map(|closure| {
            let creator = creators.get(&BodyOwner::Closure(closure.id)).copied();
            let sources = closure.captures.iter().map(|it| it.source_local);
            sources.filter_map(move |source| Some((creator?, source)))
        });
        let captured = captures
            .map(|variable| declared(mir, &creators, variable))
            .collect();
        let has_getters = makes_erased_getters(mir);
        let mut descriptors = mir.classes.iter().flat_map(|class| &class.descriptors);
        Self {
            creators,
            captured,
            writes,
            mir,
            captures: capture_types(&mir.closures),
            fields: StoredFields::of(&mir.classes, &mir.interfaces, &mir.accessor_fields),
            overridable: overridable_methods(mir),
            has_getters,
            has_setters: has_getters || descriptors.any(|it| it.setter.is_some()),
            known: RefCell::new(HashMap::new()),
        }
    }

    /// What a call of the closure `id` does.
    pub(crate) fn closure(&self, id: ClosureId) -> Footprint {
        match self.mir.closure(id) {
            Some(closure)
                if !closure.is_async
                    && !closure.is_generator
                    && self.creators.contains_key(&BodyOwner::Closure(id)) =>
            {
                self.body(closure.as_mir_body())
            }
            _ => Footprint::anything(),
        }
    }

    /// What one run of `body` does.
    pub(crate) fn body(&self, body: MirBody<'a>) -> Footprint {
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
        for cells in [&mut found.reads, &mut found.writes] {
            cells.variables.retain(|(owner, _)| *owner != body.owner);
        }
        self.known.borrow_mut().insert(body.owner, found.clone());
        found
    }

    /// The variable `local` of `body`, if closures capture it.
    fn variable(&self, body: MirBody<'a>, local: LocalId) -> Option<Variable> {
        let variable = declared(self.mir, &self.creators, (body.owner, local));
        self.captured.contains(&variable).then_some(variable)
    }

    /// The one closure that `local` of `body` ever holds.
    pub(crate) fn held_closure(&self, body: MirBody<'_>, local: LocalId) -> Option<ClosureId> {
        closure_in(body, local).filter(|_| !self.writes.is_rebound(body.owner, local))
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
            Statement::Assign { dest, value } => {
                let mut found = self.value(body, Some(*dest), value);
                found.add(&self.stored(body, &Place::Local(*dest)));
                found
            }
            Statement::AssignPlace { place, value } => {
                let dest = match place {
                    Place::Local(local) => Some(*local),
                    Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => None,
                };
                let mut found = self.value(body, dest, value);
                found.add(&self.stored(body, place));
                found
            }
            Statement::DictEntryUpdate {
                base,
                index,
                default,
                current,
                value,
            } => {
                let mut found = self.value(body, Some(*current), value);
                found.add(&self.operand(body, index));
                found.add(&self.operand(body, default));
                found.add(&Footprint::reading(Cells::of_records()));
                let entry = Place::Index {
                    base: *base,
                    index: Box::new(index.clone()),
                    negative: NegativeIndex::OutOfRange,
                    bounds: IndexBounds::Total,
                };
                found.add(&self.stored(body, &entry));
                found
            }
        }
    }

    /// What a store into `place` does.
    fn stored(&self, body: MirBody<'a>, place: &Place) -> Footprint {
        match place {
            Place::Local(local) => {
                Footprint::writing(Cells::of_variable(self.variable(body, *local)))
            }
            Place::Field { base, field } if self.is_place(body, *base, *field) => {
                Footprint::writing(Cells::of_field(*field))
            }
            Place::Index { base, .. } if self.is_list(body, *base) => {
                Footprint::writing(self.items_of(body, &Operand::Copy(Place::Local(*base))))
            }
            Place::Index { base, index, .. }
                if !self.has_setters
                    && self.is_scalar(body, index)
                    && self.type_is(body, &Operand::Copy(Place::Local(*base)), |ty| {
                        matches!(ty, Type::Dict(..))
                    }) =>
            {
                Footprint::writing(Cells::of_records())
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
                found.add(&self.stored(body, &Place::Local(*dest)));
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
            // It may show the whole of any object it is given. Python asks the object.
            Callee::Builtin(BuiltinFn::ConsoleLog { .. })
                if !self.has_getters && !self.is_python(body) =>
            {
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

    /// The items of `list`.
    fn items_of(&self, body: MirBody<'a>, list: &Operand) -> Cells {
        Cells::of_lists(Items::of(&self.mir.types, self.type_of(body, list)))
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
        let is_typescript = effects.language == Language::TypeScript;
        let only_scalars = || {
            let mut all = true;
            value.reads(|operand| all &= self.is_scalar(body, operand));
            all
        };
        // An operator takes `undefined` and `null` too.
        let only_scalars_or_none = || {
            let mut all = true;
            value.reads(|operand| {
                all &= self.is_scalar(body, operand)
                    || self.type_is(body, operand, |ty| match ty {
                        Type::Optional(held, _) => self.mir.types.get(*held).is_some_and(is_scalar),
                        _ => false,
                    });
            });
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
                let given = self.operand_type(body, operand);
                let may_be_none = |ty| match self.mir.types.get(ty) {
                    Some(Type::Optional(held, _)) => Some(*held) == given,
                    _ => false,
                };
                if slot == given
                    || slot.is_some_and(may_be_none)
                    || (self.is_scalar(body, operand) && !slot.is_some_and(names_one))
                {
                    Footprint::default()
                } else {
                    Footprint::anything()
                }
            }
            Rvalue::Len { operand } | Rvalue::IsEmpty { operand, .. } => {
                match self.type_of(body, operand) {
                    Some(Type::String) => Footprint::default(),
                    Some(Type::List(_) | Type::Tuple(_)) => {
                        Footprint::reading(self.items_of(body, operand))
                    }
                    _ => Footprint::anything(),
                }
            }
            // They read every item of a list, and the item may be a list too.
            Rvalue::ListCopy { .. } | Rvalue::ListConcat { .. } | Rvalue::ListToSet { .. } => {
                Footprint::anything()
            }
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
                if is_typescript && only_scalars() =>
            {
                Footprint::default()
            }
            Rvalue::Binary { .. } | Rvalue::Unary { .. }
                if is_typescript && only_scalars_or_none() =>
            {
                Footprint::default()
            }
            Rvalue::PrimitiveCast { op, .. }
                if is_typescript && (*op == PrimitiveCastOp::ToBool || only_scalars_or_none()) =>
            {
                Footprint::default()
            }
            // What it is given is all it reads.
            _ if dest.is_some_and(|local| effects.none(local, value)) => Footprint::default(),
            _ => Footprint::anything(),
        }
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
        let variable = match place {
            Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. } => self.variable(body, *local),
            Place::Global { .. } => None,
        };
        let mut found = Footprint::reading(Cells::of_variable(variable));
        if let Place::Index { index, .. } = place {
            found.add(&self.operand(body, index));
        }
        let part = match place {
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
                    Footprint::reading(self.items_of(body, &Operand::Copy(Place::Local(*base))))
                }
                // Past the end it answers `undefined`, which a slot for an object
                // cannot hold.
                (Some(Type::List(item)), IndexBounds::Total)
                    if matches!(
                        self.mir.types.get(*item),
                        Some(Type::Float | Type::String | Type::Bool | Type::Optional(..))
                    ) && !self.is_python(body) =>
                {
                    Footprint::reading(self.items_of(body, &Operand::Copy(Place::Local(*base))))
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
                    Footprint::reading(Cells::of_records())
                }
                _ => Footprint::anything(),
            },
            // A part of a tuple never moves, but the tuple may be a list's buffer.
            Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                Footprint::anything()
            }
        };
        found.add(&part);
        found
    }

    /// Whether `body` is Python's.
    fn is_python(&self, body: MirBody<'a>) -> bool {
        let effects = Effects::of_body(self.mir, body, &self.captures, &self.fields);
        effects.language == Language::Python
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
            Place::Index { base, .. } => {
                let held = self.mir.types.get(type_of(*base)?)?;
                if let Type::List(item) | Type::Dict(_, item) = held {
                    return Some(*item);
                }
                matches!(held, Type::String).then(|| type_of(*base))?
            }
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

/// The variable that `variable` is, in the body that declares it: a capture is another
/// name for a variable of the body that makes the closure.
fn declared(
    mir: &Mir,
    creators: &HashMap<BodyOwner, BodyOwner>,
    mut variable: Variable,
) -> Variable {
    while let (BodyOwner::Closure(id), local) = variable
        && let Some(closure) = mir.closure(id)
        && let Some(capture) = (closure.captures.iter()).find(|it| it.target_local == Some(local))
        && let Some(creator) = creators.get(&variable.0)
    {
        variable = (*creator, capture.source_local);
    }
    variable
}

/// The value of `local` in `body`, if it is given one only and never read before.
fn only_value(body: MirBody<'_>, local: LocalId) -> Option<&Rvalue> {
    let decl = body.local_decl(local)?;
    let has_another = matches!(decl.kind, LocalKind::Param { .. });
    if has_another || !matches!(decl.init, LocalInit::Definite) {
        return None;
    }
    let mut found = None;
    for block in body.blocks {
        for statement in &block.statements {
            if statement.defs() == Some(local) && found.replace(statement.value()?).is_some() {
                return None;
            }
        }
        if block.terminator.as_ref().and_then(Terminator::defs) == Some(local) {
            return None;
        }
    }
    found
}

/// The closure that `local` of `body` holds, if it is given one value, a closure.
pub(crate) fn closure_in(body: MirBody<'_>, local: LocalId) -> Option<ClosureId> {
    if let Rvalue::Closure { id, .. } = only_value(body, local)? {
        Some(*id)
    } else {
        None
    }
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
        let targets = terminator.map_or_else(Vec::new, Terminator::successors);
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
