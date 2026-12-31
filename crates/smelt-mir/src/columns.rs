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

use smelt_hir::{ListCallbackOp, Span, Symbol, Type, TypeId};

use crate::int_bools::operand_ty;
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, ClosureId, LocalId, Mir, MirBody, Operand, Place, Read,
    Rvalue, Statement, Terminator,
};

/// How many loops have to read few fields before columns are worth their cost.
const LOOPS: usize = 2;

/// What keeps the lists of a record type as rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kept {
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
    /// Decide for `mir`. A record in `shared` is a handle that several names reach, and
    /// is left out.
    #[must_use]
    pub fn of(mir: &Mir, shared: &HashSet<Symbol>) -> Self {
        let listed = mir.types.all().iter().filter_map(|ty| match ty {
            Type::List(item) => record_of(mir, *item),
            _ => None,
        });
        let mut reading = Reading {
            mir,
            candidates: listed.filter(|record| !shared.contains(record)).collect(),
            kept: BTreeMap::new(),
            loops: HashMap::new(),
            callbacks: HashSet::new(),
            mappers: HashSet::new(),
        };
        if reading.candidates.is_empty() {
            return Self::default();
        }
        reading.read_types();
        reading.read_callbacks();
        for body in mir.bodies() {
            reading.read_body(body);
        }
        let mut answer = Self::default();
        for record in reading.candidates {
            let loops = reading.loops.get(&record).copied().unwrap_or_default();
            if let Some(reason) = reading.kept.get(&record) {
                answer.kept.insert(record, *reason);
            } else if loops < LOOPS {
                answer.kept.insert(record, (Kept::FewLoops, None));
            } else {
                answer.stored.insert(record);
            }
        }
        answer
    }
}

/// The record `ty` is: a plain object type of the program, without methods or type
/// parameters.
fn record_of(mir: &Mir, ty: TypeId) -> Option<Symbol> {
    let Some(Type::Class { name, args }) = mir.types.get(ty) else {
        return None;
    };
    let own = mir.interface_named(*name)?;
    let is_plain = args.is_empty() && own.methods.is_empty() && !own.fields.is_empty();
    (is_plain && !mir.has_class(*name)).then_some(*name)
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

    /// What holds a record itself: only a list may. A function type says nothing here: the
    /// functions that have it are read, and the calls of them.
    fn read_types(&mut self) {
        for kind in self.mir.types.all() {
            let held: Vec<_> = match kind {
                Type::List(_) | Type::Function(_) => continue,
                _ => kind.children().collect(),
            };
            for part in held {
                if let Some(record) = self.record(Some(part)) {
                    self.keep(record, Kept::Held, None);
                }
            }
        }
        for global in &self.mir.globals {
            if let Some(record) = self.record(Some(global.ty)) {
                self.keep(record, Kept::Held, None);
            }
        }
        let interfaces = self.mir.interfaces.iter().flat_map(|own| &own.fields);
        let classes = self.mir.classes.iter().flat_map(|own| &own.fields);
        for field in interfaces.chain(classes) {
            if let Some(record) = self.record(Some(field.ty)) {
                self.keep(record, Kept::Held, Some(field.span));
            }
        }
        for function in &self.mir.functions {
            if let Some(record) = self.record(Some(function.return_ty)) {
                self.keep(
                    record,
                    Kept::Held,
                    function.blocks.first().map(|block| block.span),
                );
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
            for (local, id) in made {
                let reads = body.view().read_count(local);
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
        let mut reader = Reader {
            program: self,
            body,
            block: first,
            elements: HashMap::new(),
            made: HashSet::new(),
        };
        reader.read_params();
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
        reader.count_loops();
    }
}

impl Reader<'_, '_> {
    /// The type of a local.
    fn ty(&self, local: LocalId) -> Option<TypeId> {
        self.body.local_decl(local).map(|decl| decl.ty)
    }

    /// Keep `record` as rows for what the statement being read does.
    fn keep(&mut self, record: Symbol, why: Kept) {
        self.program.keep(record, why, Some(self.block.span));
    }

    /// A parameter is an element only in a callback.
    fn read_params(&mut self) {
        let is_callback = matches!(self.body.owner, BodyOwner::Closure(id) if self.program.callbacks.contains(&id));
        for param in self.body.params {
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

    /// Finds the records that the body makes, each used in one place.
    fn find_made(&mut self) {
        for (dest, value) in self.body.blocks.iter().flat_map(assigned) {
            if !is_new_record(value) || self.program.record(self.ty(dest)).is_none() {
                continue;
            }
            let view = self.body.view();
            if view.read_count(dest) == 1 && view.assignment_count(dest) == 1 {
                self.made.insert(dest);
            }
        }
    }

    /// Counts the loops of the body that read few fields of an element.
    fn count_loops(&mut self) {
        let elements = std::mem::take(&mut self.elements);
        for (local, element) in elements {
            let Some(record) = self.program.record(self.ty(local)) else {
                continue;
            };
            let own = self.program.mir.interface_named(record);
            let fields = own.map_or(0, |own| own.fields.len());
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

    /// Reads one statement.
    fn read_statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Assign { dest, value } => {
                self.read_value(value);
                let Some(record) = self.program.record(self.ty(*dest)) else {
                    return;
                };
                if matches!(value, Rvalue::Use(read) if matches!(read.place(), Some(Place::Index { .. })))
                {
                    let is_looped = self.is_in_loop();
                    self.elements.entry(*dest).or_default().is_looped |= is_looped;
                } else if !is_new_record(value) {
                    self.keep(record, Kept::UsedWhole);
                }
            }
            Statement::AssignPlace { place, value } => {
                let base = match place {
                    Place::Local(local)
                    | Place::Field { base: local, .. }
                    | Place::Index { base: local, .. } => self.ty(*local),
                    Place::Global { .. } => None,
                };
                if let Some(record) = self.program.record(base) {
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
                self.read_value(value);
                if let Some(record) = self.program.record(self.ty(*dest)) {
                    self.keep(record, Kept::UsedWhole);
                }
            }
            Terminator::Return(answer) if matches!(self.body.owner, BodyOwner::Closure(id) if self.program.mappers.contains(&id)) =>
            {
                self.read_item(answer);
            }
            Terminator::Call {
                callee: Callee::Static(..),
                ..
            }
            | Terminator::Return(_) => {
                end.reads(|operand| self.read_operand(operand));
            }
            _ => end.reads(|operand| self.read_whole(operand)),
        }
    }

    /// Reads an operation.
    fn read_value(&mut self, value: &Rvalue) {
        match value {
            Rvalue::Use(operand) => {
                if let Some(Place::Index { index, .. }) = operand.place() {
                    self.read_operand(index);
                } else {
                    self.read_operand(operand);
                }
            }
            Rvalue::ListPush { list, item } => {
                self.read_operand(list);
                self.read_item(item);
            }
            Rvalue::List(items) => items.iter().for_each(|item| self.read_item(item)),
            // The list is handed on as it is, or only its length is read.
            Rvalue::Struct { .. }
            | Rvalue::Dict(_)
            | Rvalue::Closure { .. }
            | Rvalue::GlobalSet { .. }
            | Rvalue::Len { .. }
            | Rvalue::IsEmpty { .. } => value.reads(|operand| self.read_operand(operand)),
            _ if callback(value).is_some() => value.reads(|operand| self.read_operand(operand)),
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
            Some(Place::Index { index, .. }) => self.read_operand(index),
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
        if let Some(record) = self
            .program
            .listed(operand_ty(self.program.mir, self.body, operand))
        {
            self.keep(record, Kept::Operation);
        }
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
