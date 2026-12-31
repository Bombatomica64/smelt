//! Which record types can have their lists stored as one array per field.
//!
//! ```text
//! for (const one of readings) sum += one.rain;
//! ```
//!
//! The loop needs one field of each record. With one array of records it loads all of
//! them. With one array per field it loads the rain alone. That is possible where no
//! element of such a list is ever used whole, so that a name of an element is only the
//! position of its fields (`docs/design/columns.md`; `Rows` in `proofs/src`).
//!
//! The type decides, not the list: a list that crosses a call is stored alike on both
//! sides. So each use of a list or an element, anywhere in the program, has to be one
//! that this module names. Any other keeps the type as rows, and is the reason given.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use smelt_hir::list_layout::ListLayout;
use smelt_hir::{ListCallbackOp, Span, Symbol, Type, TypeId};

use crate::int_bools::operand_ty;
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, ClosureId, Constant, FuncId, LocalId, Mir, MirBody,
    MirClass, MirField, Operand, Place, Read, Rvalue, Statement, Terminator,
};

/// How many loops have to read few fields before columns are worth their cost.
const LOOPS: usize = 2;

/// What keeps the lists of a record type as rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kept {
    /// A record is one object that several names reach.
    Shared,
    /// A variable, a property, a parameter or a result holds a record, or another
    /// container than a list does.
    Held,
    /// An element is passed on, stored, returned or compared.
    UsedWhole,
    /// A property of a record is written.
    Written,
    /// A record is put into a list and named afterwards, or was not made there.
    NotNew,
    /// An operation reads or changes the list in a way that needs whole records.
    Operation,
    /// Fewer than two loops read at most half of the fields.
    FewLoops,
    /// The program asks for rows.
    Marked,
}

impl Kept {
    /// The reason in words, for the author of the program.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Shared => "a record of it changes, and several names reach it",
            Self::Held => "something other than a list holds a record of it here",
            Self::UsedWhole => "a record from a list is used whole here, not by its fields",
            Self::Written => "a field of a record is written here",
            Self::NotNew => "a record that is not made here is put into a list",
            Self::Operation => "a list is used here in a way that needs its records whole",
            Self::FewLoops => "fewer than two loops read at most half of its fields",
            Self::Marked => "it is marked `@rows`",
        }
    }
}

/// The answer for every record type that some list holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Columns {
    /// The types whose lists are stored as columns.
    pub stored: BTreeSet<Symbol>,
    /// The others, with the first reason and where it is. A reason that is about a type
    /// has no place.
    pub kept: BTreeMap<Symbol, (Kept, Option<Span>)>,
}

impl Columns {
    /// Decide for `mir`. A record in `shared` is a handle that several names reach.
    #[must_use]
    pub fn of(mir: &Mir, shared: &HashSet<Symbol>) -> Self {
        let listed = mir.types.all().iter().filter_map(|ty| match ty {
            Type::List(item) => record_of(mir, *item),
            _ => None,
        });
        let mut reading = Reading {
            mir,
            candidates: listed.collect(),
            kept: BTreeMap::new(),
            loops: HashMap::new(),
            callbacks: HashSet::new(),
            mappers: HashSet::new(),
            constructors: mir
                .classes
                .iter()
                .filter_map(|own| Some((own.constructor?, own.name)))
                .collect(),
        };
        if reading.candidates.is_empty() {
            return Self::default();
        }
        for record in reading.candidates.clone() {
            if shared.contains(&record) {
                reading.keep(record, Kept::Shared, None);
            }
        }
        reading.read_types();
        reading.read_callbacks();
        for body in mir.bodies() {
            reading.read_body(body);
        }
        let mut answer = Self::default();
        for record in reading.candidates {
            let loops = reading.loops.get(&record).copied().unwrap_or_default();
            let mark = mir.list_layouts.get(&record).map(|(layout, _)| *layout);
            if let Some(reason) = reading.kept.get(&record) {
                answer.kept.insert(record, *reason);
            } else if mark == Some(ListLayout::Rows) {
                answer.kept.insert(record, (Kept::Marked, None));
            } else if loops < LOOPS && mark.is_none() {
                answer.kept.insert(record, (Kept::FewLoops, None));
            } else {
                answer.stored.insert(record);
            }
        }
        answer
    }
}

/// The record `ty` is: an object type of the program without type parameters, or a class
/// that takes no part in inheritance.
fn record_of(mir: &Mir, ty: TypeId) -> Option<Symbol> {
    let Some(Type::Class { name, args }) = mir.types.get(ty) else {
        return None;
    };
    let is_plain = match mir.class_named(*name) {
        Some(own) => {
            let is_base = |of: &MirClass| of.base == Some(*name) || of.extra_bases.contains(name);
            own.base.is_none()
                && own.implements.is_empty()
                && own.descriptors.is_empty()
                && !own.is_abstract
                && !mir.classes.iter().any(is_base)
        }
        None => mir.interface_named(*name)?.methods.is_empty(),
    };
    (is_plain && args.is_empty() && !fields_of(mir, *name).is_empty()).then_some(*name)
}

/// The fields of the record type `name`.
#[must_use]
pub fn fields_of(mir: &Mir, name: Symbol) -> &[MirField] {
    let class = mir.class_named(name).map(|own| &own.fields);
    let own = class.or_else(|| mir.interface_named(name).map(|own| &own.fields));
    own.map_or(&[], Vec::as_slice)
}

/// One pass over the program.
struct Reading<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The record types that some list holds.
    candidates: BTreeSet<Symbol>,
    /// Those that stay rows.
    kept: BTreeMap<Symbol, (Kept, Option<Span>)>,
    /// By type, how many loops read at most half of the fields.
    loops: HashMap<Symbol, usize>,
    /// The closures that a method of a list calls with its elements, and nobody else.
    callbacks: HashSet<ClosureId>,
    /// Those of them whose answers are put into a list and are not named.
    mappers: HashSet<ClosureId>,
    /// The class that each constructor makes an object of.
    constructors: HashMap<FuncId, Symbol>,
}

/// What a body does with one local that is an element.
#[derive(Default)]
struct Element {
    /// The fields it reads.
    fields: BTreeSet<Symbol>,
    /// Whether it is bound anew on each turn of a loop.
    is_looped: bool,
}

/// One body while it is read.
struct Reader<'body, 'mir> {
    /// The program.
    program: &'body mut Reading<'mir>,
    /// The body.
    body: MirBody<'mir>,
    /// The block being read.
    block: &'mir BasicBlock,
    /// The locals that are elements.
    elements: HashMap<LocalId, Element>,
    /// The locals that a literal or a constructor gives a new record, and nothing else.
    made: HashSet<LocalId>,
    /// The locals that only ever hold a record the body made. Such a record is an object
    /// like any other: no list has it.
    own: HashSet<LocalId>,
    /// The locals that are given what another local holds, with it.
    renamed: Vec<(LocalId, LocalId, Span)>,
    /// The record whose class the body is a member of.
    member_of: Option<Symbol>,
}

impl<'mir> Reading<'mir> {
    /// Keep `record` as rows. The first reason stays.
    fn keep(&mut self, record: Symbol, why: Kept, at: Option<Span>) {
        self.kept.entry(record).or_insert((why, at));
    }

    /// The candidate that `ty` is.
    fn record(&self, ty: Option<TypeId>) -> Option<Symbol> {
        record_of(self.mir, ty?).filter(|record| self.candidates.contains(record))
    }

    /// The candidate that `ty` is a list of.
    fn listed(&self, ty: Option<TypeId>) -> Option<Symbol> {
        match self.mir.types.get(ty?)? {
            Type::List(item) => self.record(Some(*item)),
            _ => None,
        }
    }

    /// The candidates that a value of `ty` holds other than in a list of them, or whose
    /// lists are an arm of a union, a member of a set or a key in it. A function holds none: the functions of its type
    /// are read, and the calls of them.
    fn held(&self, ty: TypeId) -> BTreeSet<Symbol> {
        let mut found = BTreeSet::new();
        self.look_in(ty, &mut HashSet::new(), &mut |part, holder| {
            if !matches!(holder, Some(Type::List(_))) {
                found.extend(self.record(Some(part)));
            }
            let is_told_apart = match holder {
                Some(Type::Union(_) | Type::Set(_)) => true,
                Some(Type::Dict(key, _) | Type::JsMap(key, _)) => *key == part,
                _ => false,
            };
            if is_told_apart {
                found.extend(self.listed(Some(part)));
            }
            !matches!(self.mir.types.get(part), Some(Type::Function(_)))
        });
        found
    }

    /// The candidates that a value of `ty` holds lists of; with `fields`, also in the
    /// properties of what it holds.
    fn lists_in(&self, ty: Option<TypeId>, fields: bool) -> BTreeSet<Symbol> {
        let mut found = BTreeSet::new();
        let Some(ty) = ty else {
            return found;
        };
        let mut seen = HashSet::new();
        let mut pending = vec![ty];
        while let Some(next) = pending.pop() {
            self.look_in(next, &mut seen, &mut |part, _| {
                found.extend(self.listed(Some(part)));
                if let (true, Some(Type::Class { name, .. })) = (fields, self.mir.types.get(part)) {
                    pending.extend(fields_of(self.mir, *name).iter().map(|own| own.ty));
                }
                !matches!(self.mir.types.get(part), Some(Type::Function(_)))
            });
        }
        found
    }

    /// Calls `visit` with `ty` and each type it is made of, and the type that part is in.
    /// It answers whether to look into the part.
    fn look_in(
        &self,
        ty: TypeId,
        seen: &mut HashSet<TypeId>,
        visit: &mut dyn FnMut(TypeId, Option<&Type>) -> bool,
    ) {
        let mut pending = vec![(ty, None)];
        while let Some((part, holder)) = pending.pop() {
            if visit(part, holder)
                && seen.insert(part)
                && let Some(kind) = self.mir.types.get(part)
            {
                pending.extend(kind.children().map(|child| (child, Some(kind))));
            }
        }
    }

    /// What holds a record itself: only a list may.
    fn read_types(&mut self) {
        let globals = self.mir.globals.iter().map(|own| (own.ty, None));
        let interfaces = self.mir.interfaces.iter().flat_map(|own| &own.fields);
        let classes = self.mir.classes.iter().flat_map(|own| &own.fields);
        let fields = interfaces
            .chain(classes)
            .map(|own| (own.ty, Some(own.span)));
        let statics = self.mir.classes.iter().flat_map(|own| &own.static_fields);
        let functions = self.mir.functions.iter();
        let functions = functions.filter(|own| !self.constructors.contains_key(&own.id));
        let functions = functions.map(|own| {
            let start = own.blocks.first().map(|block| block.span);
            (own.return_ty, start)
        });
        let places: Vec<_> = globals
            .chain(fields)
            .chain(statics.map(|own| (own.ty, None)))
            .chain(functions)
            .collect();
        for (ty, at) in places {
            for record in self.held(ty) {
                self.keep(record, Kept::Held, at);
            }
        }
    }

    /// Finds the closures that only the methods of a list call.
    fn read_callbacks(&mut self) {
        let mut others = HashSet::new();
        let mut not_mappers = HashSet::new();
        for body in self.mir.bodies() {
            let made: Vec<(LocalId, ClosureId)> = body
                .blocks
                .iter()
                .flat_map(assigned)
                .filter_map(|(dest, value)| match value {
                    Rvalue::Closure { id, .. } => Some((dest, *id)),
                    _ => None,
                })
                .collect();
            if made.is_empty() {
                continue;
            }
            let mut calls: HashMap<LocalId, usize> = HashMap::new();
            let mut maps: HashMap<LocalId, usize> = HashMap::new();
            for value in body.blocks.iter().flat_map(operations) {
                let Some(called) = callback(value).and_then(Operand::local) else {
                    continue;
                };
                *calls.entry(called).or_default() += 1;
                if matches!(
                    value,
                    Rvalue::ListCallback {
                        op: ListCallbackOp::Map,
                        ..
                    }
                ) {
                    *maps.entry(called).or_default() += 1;
                }
            }
            let read_counts = body.view().read_counts();
            for (local, id) in made {
                let reads = read_counts.get(&local).copied().unwrap_or_default();
                self.callbacks.insert(id);
                if calls.get(&local).copied().unwrap_or_default() != reads {
                    others.insert(id);
                }
                if maps.get(&local).copied().unwrap_or_default() != reads {
                    not_mappers.insert(id);
                }
            }
        }
        self.callbacks.retain(|id| !others.contains(id));
        self.mappers = &self.callbacks - &not_mappers;
    }

    /// Reads one body.
    fn read_body(&mut self, body: MirBody<'mir>) {
        let Some(first) = body.blocks.first() else {
            return;
        };
        let member_of = match body.owner {
            BodyOwner::Function(id) => self.constructors.get(&id).copied().or_else(|| {
                let mut classes = self.mir.classes.iter();
                let own = classes.find(|own| own.methods.contains(&id));
                own.map(|own| own.name)
            }),
            BodyOwner::Closure(_) => None,
        };
        let mut reader = Reader {
            program: self,
            body,
            block: first,
            elements: HashMap::new(),
            made: HashSet::new(),
            own: HashSet::new(),
            renamed: Vec::new(),
            member_of,
        };
        reader.read_params();
        reader.read_locals();
        reader.find_made();
        for block in body.blocks {
            reader.block = block;
            for statement in &block.statements {
                reader.read_statement(statement);
            }
            if let Some(end) = &block.terminator {
                reader.read_end(end);
            }
        }
        reader.follow_names();
        reader.count_loops();
    }
}

/// What a call gives to a function and takes from it.
#[derive(Default)]
struct Called {
    /// The type of each parameter.
    params: Vec<Option<TypeId>>,
    /// The type of the answer.
    answer: Option<TypeId>,
}

impl Reader<'_, '_> {
    /// The type of a local.
    fn ty(&self, local: LocalId) -> Option<TypeId> {
        self.body.local_decl(local).map(|decl| decl.ty)
    }

    /// Whether the body makes the object of a class.
    fn is_constructor(&self) -> bool {
        matches!(self.body.owner, BodyOwner::Function(id) if self.program.constructors.contains_key(&id))
    }

    /// Keep `record` as rows for what the statement being read does.
    fn keep(&mut self, record: Symbol, why: Kept) {
        self.program.keep(record, why, Some(self.block.span));
    }

    /// A parameter is an element only in a callback. The object that a method is called
    /// on is none: the call names it whole.
    fn read_params(&mut self) {
        let is_callback = matches!(self.body.owner, BodyOwner::Closure(id) if self.program.callbacks.contains(&id));
        let is_method = self.member_of.is_some() && !self.is_constructor();
        for param in self.body.params.iter().skip(usize::from(is_method)) {
            let Some(decl) = self.body.local_decl(*param) else {
                continue;
            };
            let Some(record) = self.program.record(Some(decl.ty)) else {
                continue;
            };
            if is_callback {
                self.elements.entry(*param).or_default().is_looped = true;
            } else {
                self.program.keep(record, Kept::UsedWhole, Some(decl.span));
            }
        }
    }

    /// A variable that is no element may not hold a record in another value.
    fn read_locals(&mut self) {
        for decl in self.body.locals {
            let is_element = self.program.record(Some(decl.ty)).is_some();
            for record in self.program.held(decl.ty) {
                if !is_element {
                    self.program.keep(record, Kept::Held, Some(decl.span));
                }
            }
        }
    }

    /// Finds the records that the body makes, each used in one place.
    fn find_made(&mut self) {
        let written = self.body.blocks.iter().flat_map(assigned);
        let literals = written.filter(|(_, value)| is_new_record(value));
        let constructed = self
            .body
            .blocks
            .iter()
            .filter_map(|block| match block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Static(id, _),
                    dest,
                    ..
                }) => self.program.constructors.contains_key(&id).then_some(dest),
                _ => None,
            });
        let made: Vec<LocalId> = literals
            .map(|(dest, _)| dest)
            .chain(constructed)
            .filter(|dest| self.program.record(self.ty(*dest)).is_some())
            .collect();
        if made.is_empty() {
            return;
        }
        let writes = self.body.view().assignment_counts();
        let mut given: HashMap<LocalId, usize> = HashMap::new();
        for local in &made {
            *given.entry(*local).or_default() += 1;
        }
        given.retain(|local, count| writes.get(local) == Some(count));
        self.own = given.into_keys().collect();
        let once =
            |counts: &HashMap<LocalId, usize>, local: &LocalId| counts.get(local) == Some(&1);
        let reads = self.body.view().read_counts();
        self.made = made
            .into_iter()
            .filter(|local| once(&reads, local) && once(&writes, local))
            .collect();
    }

    /// Counts the loops of the body that read few fields of an element.
    fn count_loops(&mut self) {
        let elements = std::mem::take(&mut self.elements);
        for (local, element) in elements {
            let Some(record) = self.program.record(self.ty(local)) else {
                continue;
            };
            let fields = fields_of(self.program.mir, record).len();
            let read = element.fields.len();
            if element.is_looped && read > 0 && read * 2 <= fields {
                *self.program.loops.entry(record).or_default() += 1;
            }
        }
    }

    /// Whether the block being read may run again after it ended.
    fn is_in_loop(&self) -> bool {
        let mut pending = following(self.block);
        let mut seen: HashSet<BlockId> = HashSet::new();
        while let Some(next) = pending.pop() {
            if seen.insert(next)
                && let Some(block) = self.body.blocks.iter().find(|block| block.id == next)
            {
                pending.extend(following(block));
            }
        }
        seen.contains(&self.block.id)
    }

    /// Whether `value` is a variable that holds a record.
    fn names_record(&self, value: &Rvalue) -> bool {
        matches!(value, Rvalue::Use(read)
            if read.local().is_some_and(|local| self.program.record(self.ty(local)).is_some()))
    }

    /// A second name of an element reads it as the first does. Of anything else, it is a
    /// use of the whole record.
    fn follow_names(&mut self) {
        for (name, source, at) in std::mem::take(&mut self.renamed).into_iter().rev() {
            let read = self.elements.remove(&name).unwrap_or_default();
            if let Some(element) = self.elements.get_mut(&source) {
                element.fields.extend(read.fields);
            } else if let Some(record) = self.program.record(self.ty(name)) {
                self.program.keep(record, Kept::UsedWhole, Some(at));
            }
        }
    }

    /// Reads an operation that gives `dest` its value.
    fn read_assigned(&mut self, dest: LocalId, value: &Rvalue) {
        if let Rvalue::ClosureCall { callee, args } = value {
            value.reads(|operand| self.read_operand(operand));
            self.read_call(&self.called_value(callee), args, dest);
        } else if !self.names_record(value) {
            self.read_value(value);
        }
        let Some(record) = self.program.record(self.ty(dest)) else {
            return;
        };
        if reads_element(value) {
            let is_looped = self.is_in_loop();
            self.elements.entry(dest).or_default().is_looped |= is_looped;
        } else if let Rvalue::Use(read) = value
            && let Some(Place::Local(source)) = read.place()
        {
            self.renamed.push((dest, *source, self.block.span));
        } else if !is_new_record(value) {
            self.keep(record, Kept::UsedWhole);
        }
    }

    /// Reads one statement.
    fn read_statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Assign { dest, value } => self.read_assigned(*dest, value),
            Statement::AssignPlace { place, value } => {
                let base = match place {
                    Place::Local(local)
                    | Place::Field { base: local, .. }
                    | Place::Index { base: local, .. } => self.ty(*local),
                    Place::Global { .. } => None,
                };
                // Its own methods and constructor write an object that is in no list.
                if let Some(record) = self.program.record(base)
                    && self.member_of != Some(record)
                {
                    self.keep(record, Kept::Written);
                }
                if let (Some(record), Place::Index { .. }) = (self.program.listed(base), place) {
                    self.keep(record, Kept::Operation);
                }
                self.read_value(value);
            }
            Statement::DictEntryUpdate { .. } => statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    self.read_whole(operand);
                }
            }),
            Statement::StorageLive(_) => {}
        }
    }

    /// Reads the end of a block.
    fn read_end(&mut self, end: &Terminator) {
        match end {
            Terminator::Call {
                callee: Callee::Op(value, _),
                dest,
                ..
            } => {
                self.read_assigned(*dest, value);
            }
            Terminator::Return(answer) if matches!(self.body.owner, BodyOwner::Closure(id) if self.program.mappers.contains(&id)) =>
            {
                self.read_item(answer);
            }
            Terminator::Call {
                callee: Callee::Static(id, _),
                args,
                dest,
                ..
            } => {
                end.reads(|operand| self.read_operand(operand));
                self.read_call(&self.called(*id), args, *dest);
            }
            // A constructor answers the object it made.
            Terminator::Return(_) if self.is_constructor() => {}
            Terminator::Return(_) => end.reads(|operand| self.read_operand(operand)),
            Terminator::Call {
                callee: Callee::Builtin(_),
                ..
            } => {
                end.reads(|operand| self.read_shown(operand));
            }
            _ => end.reads(|operand| self.read_whole(operand)),
        }
    }

    /// Reads a call of a function that the program writes: it has to take and answer each
    /// list at the type the list has here. A generic one takes a list of any element.
    fn read_call(&mut self, called: &Called, args: &[Operand], dest: LocalId) {
        for (index, arg) in args.iter().enumerate() {
            let given = operand_ty(self.program.mir, self.body, arg);
            if called.params.get(index).copied().flatten() != given {
                self.keep_lists(given);
            }
        }
        if called.answer != self.ty(dest) {
            self.keep_lists(self.ty(dest));
        }
    }

    /// What a function of the program takes and answers.
    fn called(&self, id: FuncId) -> Called {
        let own = self.program.mir.function(id);
        let ty = |param: &LocalId| {
            let index = usize::try_from(param.0).ok()?;
            Some(own?.locals.get(index)?.ty)
        };
        Called {
            params: own.map_or_else(Vec::new, |own| own.params.iter().map(ty).collect()),
            answer: own.map(|own| own.return_ty),
        }
    }

    /// What a function value takes and answers.
    fn called_value(&self, value: &Operand) -> Called {
        let ty = operand_ty(self.program.mir, self.body, value);
        match ty.and_then(|ty| self.program.mir.types.get(ty)) {
            Some(Type::Function(own)) => Called {
                params: own.params.iter().copied().map(Some).collect(),
                answer: Some(own.return_ty),
            },
            _ => Called::default(),
        }
    }

    /// Keep each record that a value of `ty` holds a list of.
    fn keep_lists(&mut self, ty: Option<TypeId>) {
        for record in self.program.lists_in(ty, false) {
            self.keep(record, Kept::Operation);
        }
    }

    /// Reads an operand whose whole contents are shown or copied.
    fn read_shown(&mut self, operand: &Operand) {
        self.read_operand(operand);
        for record in self
            .program
            .lists_in(operand_ty(self.program.mir, self.body, operand), true)
        {
            self.keep(record, Kept::Operation);
        }
    }

    /// Reads an operation.
    fn read_value(&mut self, value: &Rvalue) {
        match value {
            Rvalue::Use(operand) => {
                if let Some(Place::Index { base, index, .. }) = operand.place() {
                    self.read_operand(index);
                    self.check_list(self.ty(*base));
                } else {
                    self.read_operand(operand);
                }
            }
            Rvalue::ListPush { list, item } => {
                self.read_list(list);
                self.read_item(item);
            }
            Rvalue::List(items) => items.iter().for_each(|item| self.read_item(item)),
            // The list is handed on as it is.
            Rvalue::Struct { .. }
            | Rvalue::Dict(_)
            | Rvalue::Closure { .. }
            | Rvalue::GlobalSet { .. } => value.reads(|operand| self.read_operand(operand)),
            Rvalue::Len { .. } | Rvalue::IsEmpty { .. } | Rvalue::PythonListRead { .. } => {
                value.reads(|operand| self.read_list(operand));
            }
            Rvalue::JsonStringify { .. }
            | Rvalue::StructuredClone { .. }
            | Rvalue::PyRepr { .. } => {
                value.reads(|operand| self.read_shown(operand));
            }
            _ if callback(value).is_some() => value.reads(|operand| self.read_list(operand)),
            _ if hands_on(value) => value.reads(|operand| self.read_operand(operand)),
            _ => value.reads(|operand| self.read_whole(operand)),
        }
    }

    /// Reads what is put into a list.
    fn read_item(&mut self, item: &Operand) {
        let Some(record) = self
            .program
            .record(operand_ty(self.program.mir, self.body, item))
        else {
            return self.read_operand(item);
        };
        if !item.local().is_some_and(|local| self.made.contains(&local)) {
            self.keep(record, Kept::NotNew);
        }
    }

    /// Reads the list of an operation on one, or another operand of it.
    fn read_list(&mut self, list: &Operand) {
        self.read_operand(list);
        self.check_list(operand_ty(self.program.mir, self.body, list));
    }

    /// Only what is a list is used as one: what may be a list is another Rust type.
    fn check_list(&mut self, ty: Option<TypeId>) {
        let kind = ty.and_then(|ty| self.program.mir.types.get(ty));
        if matches!(kind, Some(Type::Optional(..) | Type::Union(_))) {
            self.keep_lists(ty);
        }
    }

    /// Reads an operand where a list may stand, but no record.
    fn read_operand(&mut self, operand: &Operand) {
        match operand.place() {
            Some(Place::Field { base, field }) => {
                if self.program.record(self.ty(*base)).is_some() {
                    self.elements
                        .entry(*base)
                        .or_default()
                        .fields
                        .insert(*field);
                }
            }
            Some(Place::Index { base, index, .. }) => {
                self.read_operand(index);
                self.check_list(self.ty(*base));
            }
            Some(Place::Local(local)) if self.own.contains(local) => return,
            _ => {}
        }
        if let Some(record) = self
            .program
            .record(operand_ty(self.program.mir, self.body, operand))
        {
            self.keep(record, Kept::UsedWhole);
        }
    }

    /// Reads an operand of something that this module does not name.
    fn read_whole(&mut self, operand: &Operand) {
        self.read_operand(operand);
        self.keep_lists(operand_ty(self.program.mir, self.body, operand));
    }
}

/// The blocks that may run after `block`.
fn following(block: &BasicBlock) -> Vec<BlockId> {
    block
        .terminator
        .as_ref()
        .map(Terminator::successors)
        .unwrap_or_default()
}

/// Whether `value` is an element of a list.
fn reads_element(value: &Rvalue) -> bool {
    match value {
        Rvalue::Use(read) => matches!(read.place(), Some(Place::Index { .. })),
        Rvalue::PythonListRead { .. } => true,
        _ => false,
    }
}

/// Whether `value` makes a record that nothing else names.
const fn is_new_record(value: &Rvalue) -> bool {
    matches!(value, Rvalue::Struct { .. } | Rvalue::Dict(_))
}

/// What a block assigns to its locals.
fn assigned(block: &BasicBlock) -> impl Iterator<Item = (LocalId, &Rvalue)> {
    block
        .statements
        .iter()
        .filter_map(|statement| match statement {
            Statement::Assign { dest, value } => Some((*dest, value)),
            _ => None,
        })
}

/// The operations of a block, the one it ends with included.
fn operations(block: &BasicBlock) -> impl Iterator<Item = &Rvalue> {
    let end = block.terminator.as_ref().and_then(|end| match end {
        Terminator::Call {
            callee: Callee::Op(value, _),
            ..
        } => Some(&**value),
        _ => None,
    });
    block
        .statements
        .iter()
        .filter_map(Statement::value)
        .chain(end)
}

/// Whether `value` at most hands its operands on whole: to a container, out of one, or
/// where one of them may be missing. None of these asks which list one is.
fn hands_on(value: &Rvalue) -> bool {
    let is_absent = |operand: &Operand| {
        matches!(
            operand,
            Operand::Const(Constant::None | Constant::Undefined)
        )
    };
    match value {
        Rvalue::Binary { lhs, rhs, .. } => is_absent(lhs) || is_absent(rhs),
        Rvalue::Tuple(_)
        | Rvalue::TupleIndex { .. }
        | Rvalue::PresentValue { .. }
        | Rvalue::OptionalCoalesce { .. }
        | Rvalue::OptionalDefault { .. }
        | Rvalue::OptionalIndex { .. }
        | Rvalue::DictGet { .. }
        | Rvalue::DictSet { .. }
        | Rvalue::DictSetDefault { .. }
        | Rvalue::DictContainsKey { .. }
        | Rvalue::DictRemoveKey { .. }
        | Rvalue::DictProjection { .. }
        | Rvalue::CollectionNext { .. }
        | Rvalue::CheckedCollectionNext { .. }
        | Rvalue::CollectionAt { .. } => true,
        _ => false,
    }
}

/// The callback of a method that walks a list and keeps none of its elements.
fn callback(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::ListCallback { op, callback, .. } => match op {
            ListCallbackOp::Map
            | ListCallbackOp::ForEach
            | ListCallbackOp::Some
            | ListCallbackOp::Every
            | ListCallbackOp::FindIndex
            | ListCallbackOp::FindLastIndex => Some(callback),
            ListCallbackOp::FlatMap
            | ListCallbackOp::Filter
            | ListCallbackOp::Find
            | ListCallbackOp::FindLast => None,
        },
        Rvalue::ListReduce {
            initial: Some(_),
            callback,
            ..
        } => Some(callback),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
