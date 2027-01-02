//! The record types whose objects may have properties their type does not say,
//! because they go to a value without a type (`unknown`, a type parameter, a
//! dictionary) or come from one.
//!
//! ```text
//! interface Bare { a: number }
//! function fill(value: unknown) { (value as { b: number }).b = 5; }
//! const one: Bare = { a: 1 };  fill(one);            // `one` has a `b` now
//! const two: Bare = JSON.parse('{"a":1,"b":5}');     // `two` always had one
//! ```
//!
//! `crate::stray_storage` asks: a slot that answers a property the object's type
//! does not declare has to keep a value of any type there.
//!
//! The answer is an upper bound, by one rule: an object passes between a record
//! type and a value without a type only in a statement (or call) that holds both,
//! so a statement that holds both names the record. Which positions a statement
//! has comes from the MIR's own traversal ([`smelt_mir::traversal`]), where a new
//! operation cannot be left out. Two ways need no second type beside the record:
//! an operation that makes one out of operands that hold none (`JSON.parse`), and
//! a thrown value, which is caught as `unknown`.
//!
//! Not every value that stands in a statement is handed on by it ([`Taken`]):
//! `Object.keys(o)` casts `o` to a dictionary only to read its keys, `{ ...o }`
//! takes its properties, and a literal written for a record is a dictionary only
//! until it is stored ([`Temporaries`]).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the scan is shared by the view plan and the storage of undeclared properties"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{DictProjectionOp, Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, Body, BuiltinFn, Callee, Constant, GlobalProjection, LocalDecl, LocalId, Mir,
    Operand, Place, Rvalue, Statement, Terminator,
};

use crate::classify::{
    declared_local_type, record_field_type, record_fields, record_property, strip_optionals,
};

/// The record types of `mir` whose objects may have properties besides those they
/// declare; see the module docs.
pub(crate) fn of(mir: &Mir) -> HashSet<Symbol> {
    let mut scan = Scan {
        mir,
        held: HashMap::new(),
        found: HashSet::new(),
    };
    for function in &mir.functions {
        scan.body(&function.locals, &function.blocks, function.return_ty);
    }
    for closure in &mir.closures {
        scan.body(&closure.locals, &closure.blocks, closure.return_ty);
    }
    scan.found
}

/// What a value of one type may hold.
#[derive(Default)]
struct Held {
    /// The records it is or leads to, through containers and properties.
    records: HashSet<Symbol>,
    /// Whether it holds a value without a type, not counting the properties of
    /// its records.
    untyped: bool,
    /// The records in each dictionary it holds: an object of any other record is
    /// there only as the dictionary itself.
    dictionaries: Vec<HashSet<Symbol>>,
}

/// What an operation takes of an object it is given.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Taken {
    /// Its keys or its text: whoever has the result has nothing of the object.
    Reading,
    /// The values of its properties, but not the object.
    Properties,
}

/// What `value` takes of each object it does not hand on.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "an operation that is not here hands on the whole object"
)]
pub(crate) fn taken(value: &Rvalue) -> Vec<(&Operand, Taken)> {
    match value {
        Rvalue::DictContainsKey { dict, .. }
        | Rvalue::EnumeratedKeyKept { object: dict, .. }
        | Rvalue::RemovalCount { object: dict }
        | Rvalue::DictProjection {
            op:
                DictProjectionOp::Keys
                | DictProjectionOp::OwnKeys
                | DictProjectionOp::OwnNames
                | DictProjectionOp::ForInKeys
                | DictProjectionOp::Symbols,
            dict,
        }
        | Rvalue::JsonStringify {
            value: dict,
            replacer: None,
        } => vec![(dict, Taken::Reading)],
        Rvalue::DictAssign { sources, .. } => sources
            .iter()
            .map(|source| (source, Taken::Properties))
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether `callee` only prints or throws text: it hands its arguments to nobody.
pub(crate) const fn only_prints(callee: &Callee) -> bool {
    match callee {
        Callee::Builtin(builtin) => match builtin {
            BuiltinFn::ConsoleLog { .. }
            | BuiltinFn::ConsoleWrite
            | BuiltinFn::ConsoleErrorWrite
            | BuiltinFn::PanicThrow => true,
            BuiltinFn::ErasedListWriteBack
            | BuiltinFn::AddPrototypeMember
            | BuiltinFn::RemovePrototypeMember
            | BuiltinFn::ListedPrototypeMembers => false,
        },
        Callee::Static(..) | Callee::BaseInit(_) | Callee::Indirect(_) | Callee::Op(..) => false,
    }
}

/// The temporaries of one body that are written once and read once, and stand
/// for less than their type says.
#[derive(Default)]
pub(crate) struct Temporaries<'mir> {
    /// Those whose one reader takes only this of them.
    taken: HashMap<LocalId, Taken>,
    /// Those that are a literal with these properties.
    literals: HashMap<LocalId, &'mir [(Operand, Operand)]>,
}

impl<'mir> Temporaries<'mir> {
    /// Those of the body with `locals` and `blocks`.
    pub(crate) fn of(locals: &'mir [LocalDecl], blocks: &'mir [BasicBlock]) -> Self {
        let single = Body { locals, blocks }.single_use_temps();
        let mut found = Self::default();
        for block in blocks {
            if let Some(Terminator::Call { callee, args, .. }) = &block.terminator
                && only_prints(callee)
            {
                for operand in args {
                    if let Some(Place::Local(local)) = operand.place()
                        && single.contains(local)
                    {
                        found.taken.insert(*local, Taken::Reading);
                    }
                }
            }
            let called = match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    dest,
                    ..
                }) => Some((&**value, Some(*dest))),
                _ => None,
            };
            let statements = block
                .statements
                .iter()
                .filter_map(|statement| Some((statement.value()?, statement.defs())));
            for (value, dest) in statements.chain(called) {
                for (operand, taken) in taken(value) {
                    if let Some(Place::Local(local)) = operand.place()
                        && single.contains(local)
                    {
                        found.taken.insert(*local, taken);
                    }
                }
                if let (Rvalue::Dict(entries), Some(local)) = (value, dest)
                    && single.contains(&local)
                {
                    found.literals.insert(local, entries);
                }
            }
        }
        found
    }

    /// What the one reader of `local` takes of it, when that is less than the object.
    pub(crate) fn taken_of(&self, local: LocalId) -> Option<Taken> {
        self.taken.get(&local).copied()
    }
}

/// The scan of one program.
struct Scan<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// [`Held`] of each type met.
    held: HashMap<TypeId, Held>,
    /// The answer so far.
    found: HashSet<Symbol>,
}

impl Scan<'_> {
    /// Judge every statement and terminator of one body.
    fn body(&mut self, locals: &[LocalDecl], blocks: &[BasicBlock], return_ty: TypeId) {
        let temporaries = Temporaries::of(locals, blocks);
        for block in blocks {
            for statement in &block.statements {
                // A closure takes its captures as they are; what it does with
                // them is in its own body.
                if matches!(statement.value(), Some(Rvalue::Closure { .. }))
                    || self.is_class_seen_in_place(locals, statement)
                {
                    continue;
                }
                let cast_for = statement
                    .value()
                    .filter(|value| matches!(value, Rvalue::Use(_) | Rvalue::UnknownCast { .. }))
                    .and_then(|_| statement.defs())
                    .and_then(|dest| temporaries.taken.get(&dest));
                if cast_for == Some(&Taken::Reading) {
                    continue;
                }
                let mut types = self.statement_types(locals, statement, &temporaries);
                if matches!(statement.value(), Some(Rvalue::GeneratorYield { .. })) {
                    types.push(return_ty);
                }
                self.judge(&types, true);
                if let (Some(value), Some(made)) = (statement.value(), statement.defs()) {
                    self.made_from_other_values(locals, value, made);
                }
            }
            if let Some(terminator) = &block.terminator {
                self.terminator(locals, terminator, return_ty);
            }
        }
    }

    /// Whether `statement` reads a class as an object of a record that sees its
    /// statics in place. The constructor it names has no type, but is not what the
    /// record is seen through.
    fn is_class_seen_in_place(&self, locals: &[LocalDecl], statement: &Statement) -> bool {
        let Statement::Assign {
            dest,
            value: Rvalue::ClassValue { class, .. },
            ..
        } = statement
        else {
            return false;
        };
        matches!(
            declared_local_type(locals, *dest).and_then(|ty| self.mir.types.get(ty)),
            Some(Type::Class { name, .. })
                if crate::structural_views::static_side_shares(self.mir, *class, *name)
        )
    }

    /// The types of everything `statement` reads, writes and names.
    fn statement_types(
        &mut self,
        locals: &[LocalDecl],
        statement: &Statement,
        temporaries: &Temporaries<'_>,
    ) -> Vec<TypeId> {
        let mut types: Vec<TypeId> = statement
            .defs()
            .and_then(|dest| declared_local_type(locals, dest))
            .into_iter()
            .collect();
        statement.visit_types(&mut |ty| types.push(ty));
        if let Some(value) = statement.value() {
            let only_properties: Vec<&Operand> = taken(value)
                .into_iter()
                .filter(|(_, taken)| *taken == Taken::Properties)
                .map(|(operand, _)| operand)
                .collect();
            let slot = statement
                .defs()
                .and_then(|dest| declared_local_type(locals, dest));
            let mut stored = Vec::new();
            value.reads(|operand| {
                let read = self.operand_type(locals, operand);
                if only_properties
                    .iter()
                    .any(|one| std::ptr::eq(*one, operand))
                {
                    types.extend(read.into_iter().flat_map(|ty| self.contents(ty)));
                    return;
                }
                let literal = match (value, operand.place()) {
                    (Rvalue::Use(_), Some(Place::Local(local))) => {
                        temporaries.literals.get(local).copied()
                    }
                    _ => None,
                };
                match (literal, slot) {
                    (Some(entries), Some(target)) if self.declares_all(target, entries) => {
                        stored.extend(entries.iter().map(|(_, held)| held));
                        types.extend(self.literal_slots(target));
                    }
                    _ => types.extend(read),
                }
            });
            for operand in stored {
                types.extend(self.operand_type(locals, operand));
            }
        }
        match statement {
            Statement::AssignPlace { place, .. } => {
                types.extend(place_type(self.mir, locals, place));
            }
            // The target is a part of a dictionary, whose type says what it holds.
            Statement::DictEntryUpdate { .. } => {
                statement.read_locals(|local| types.extend(declared_local_type(locals, local)));
            }
            Statement::Assign { .. } | Statement::StorageLive(_) => {}
        }
        // The values of a literal go to the properties it names.
        match statement.value() {
            Some(Rvalue::Struct { class, .. }) => types.extend(property_types(self.mir, *class)),
            Some(Rvalue::Dict(entries)) => {
                if let Some(slot) = statement
                    .defs()
                    .and_then(|dest| declared_local_type(locals, dest))
                {
                    types.extend(self.literal_slots(slot));
                    // `{ a: 1, b: 5 } as Bare` has a `b`.
                    if !self.declares_all(slot, entries) {
                        let records = literal_records(self.mir, slot);
                        self.found.extend(records);
                    }
                }
            }
            Some(Rvalue::GlobalSet { global, .. } | Rvalue::GlobalGet { global, .. }) => {
                types.extend(global_type(self.mir, *global));
            }
            _ => {}
        }
        types
    }

    /// Whether each record a literal stored at `slot` may be an object of declares
    /// all of `entries`; `false` when there is none, and the literal is a
    /// dictionary.
    fn declares_all(&self, slot: TypeId, entries: &[(Operand, Operand)]) -> bool {
        let records = literal_records(self.mir, slot);
        !records.is_empty()
            && records.iter().all(|record| {
                entries.iter().all(|(key, _)| {
                    matches!(key, Operand::Const(Constant::String(name))
                        if record_property(self.mir, *record, name).is_some())
                })
            })
    }

    /// The types the values of a literal stored at `slot` go to.
    fn literal_slots(&self, slot: TypeId) -> Vec<TypeId> {
        literal_records(self.mir, slot)
            .into_iter()
            .flat_map(|record| property_types(self.mir, record))
            .collect()
    }

    /// The types of what an object of `ty` holds. A value without a type holds
    /// others.
    fn contents(&self, ty: TypeId) -> Vec<TypeId> {
        let present = strip_optionals(self.mir, ty);
        match self.mir.types.get(present) {
            Some(Type::Class { name, .. }) => property_types(self.mir, *name).collect(),
            Some(Type::Dict(_, value)) => vec![*value],
            _ => vec![present],
        }
    }

    /// Name the records that `value` puts into `made` although none of its operands
    /// holds one. A literal is made of the properties it writes, an operation
    /// without operands (`new Map()`) makes an empty container, and a plain move
    /// makes nothing: `structural_views` sees the two types it goes between.
    fn made_from_other_values(&mut self, locals: &[LocalDecl], value: &Rvalue, made: LocalId) {
        if matches!(
            value,
            Rvalue::Use(_)
                | Rvalue::Struct { .. }
                | Rvalue::Dict(_)
                | Rvalue::List(_)
                | Rvalue::Set(_)
                | Rvalue::Tuple(_)
                | Rvalue::GlobalGet { .. }
        ) {
            return;
        }
        let Some(made_ty) = declared_local_type(locals, made) else {
            return;
        };
        let mut read = Vec::new();
        let mut operands = 0_usize;
        value.reads(|operand| {
            operands = operands.saturating_add(1);
            read.extend(self.operand_type(locals, operand));
        });
        if operands == 0 {
            return;
        }
        let mut records = self.held(made_ty).records.clone();
        for ty in read {
            let held = self.held(ty);
            records.retain(|record| !held.records.contains(record));
        }
        self.found.extend(records);
    }

    /// Judge the values one terminator hands over.
    fn terminator(&mut self, locals: &[LocalDecl], terminator: &Terminator, return_ty: TypeId) {
        if matches!(terminator, Terminator::Call { callee, .. } if only_prints(callee)) {
            return;
        }
        let mut types: Vec<TypeId> = terminator
            .defs()
            .and_then(|dest| declared_local_type(locals, dest))
            .into_iter()
            .collect();
        terminator.visit_types(&mut |ty| types.push(ty));
        terminator.reads(|operand| types.extend(self.operand_type(locals, operand)));
        // A dictionary beside a record in a call is one of its other values, unless
        // the parameter for the record is it.
        let mut dictionaries = true;
        match terminator {
            Terminator::Call { callee, dest, .. } => match callee {
                Callee::Static(function, _) | Callee::BaseInit(function) => {
                    dictionaries = false;
                    if let Some(target) = usize::try_from(function.0)
                        .ok()
                        .and_then(|index| self.mir.functions.get(index))
                    {
                        types.push(target.return_ty);
                        types.extend(
                            target
                                .params
                                .iter()
                                .filter_map(|param| declared_local_type(&target.locals, *param)),
                        );
                    }
                }
                Callee::Indirect(_) => dictionaries = false,
                Callee::Op(value, _) => self.made_from_other_values(locals, value, *dest),
                Callee::Builtin(_) => {}
            },
            Terminator::Return(_) => types.push(return_ty),
            Terminator::Throw(operand) => {
                let thrown = self.operand_type(locals, operand);
                for ty in thrown {
                    let records = self.held(ty).records.clone();
                    self.found.extend(records);
                }
            }
            Terminator::Goto(_)
            | Terminator::Await { .. }
            | Terminator::Switch { .. }
            | Terminator::Match { .. } => {}
        }
        self.judge(&types, dictionaries);
    }

    /// Name the records of `types` when one of them is, or holds, a value without a
    /// type, and with `dictionaries` those that one of them may have as a
    /// dictionary.
    fn judge(&mut self, types: &[TypeId], dictionaries: bool) {
        let mut records = HashSet::new();
        let mut untyped = false;
        let mut within = Vec::new();
        for ty in types {
            let held = self.held(*ty);
            records.extend(held.records.iter().copied());
            untyped |= held.untyped;
            within.extend(held.dictionaries.iter().cloned());
        }
        self.found.extend(records.into_iter().filter(|record| {
            untyped || dictionaries && within.iter().any(|held| !held.contains(record))
        }));
    }

    /// [`Held`] of `ty`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a type that is not here holds what its children hold"
    )]
    fn held(&mut self, ty: TypeId) -> &Held {
        let mir = self.mir;
        self.held.entry(ty).or_insert_with(|| {
            let mut held = Held {
                records: records_within(mir, std::iter::once(ty)),
                ..Held::default()
            };
            let mut pending = vec![ty];
            let mut seen = HashSet::new();
            while let Some(next) = pending.pop() {
                let Some(kind) = mir.types.get(next).filter(|_| seen.insert(next)) else {
                    continue;
                };
                match kind {
                    Type::Unknown | Type::TypeParam { .. } => held.untyped = true,
                    Type::Class { name, .. } => {
                        held.untyped |= crate::classes::class_name_renders_erased(mir, *name);
                    }
                    Type::Dict(_, value) => held
                        .dictionaries
                        .push(records_within(mir, std::iter::once(*value))),
                    _ => {}
                }
                pending.extend(kind.children());
            }
            held
        })
    }

    /// The type of the value `operand` reads.
    fn operand_type(&self, locals: &[LocalDecl], operand: &Operand) -> Vec<TypeId> {
        operand
            .place()
            .map_or_default(|place| place_type(self.mir, locals, place))
    }
}

/// The records a literal stored at `slot` may be an object of.
pub(crate) fn literal_records(mir: &Mir, slot: TypeId) -> Vec<Symbol> {
    let mut found = Vec::new();
    let mut pending = vec![slot];
    while let Some(ty) = pending.pop() {
        match mir.types.get(ty) {
            Some(Type::Class { name, .. }) => found.push(*name),
            Some(kind @ (Type::Optional(..) | Type::Union(_))) => {
                pending.extend(kind.children());
            }
            _ => {}
        }
    }
    found
}

/// The type of the value at `place`; for a projection this does not know, the
/// types of what it projects from and leads to.
pub(crate) fn place_type(mir: &Mir, locals: &[LocalDecl], place: &Place) -> Vec<TypeId> {
    let base = |local: LocalId| declared_local_type(locals, local);
    match place {
        Place::Local(local) => base(*local).into_iter().collect(),
        Place::Field { base: local, field } => {
            base(*local).map_or_default(|ty| projected(mir, ty, Some(*field)))
        }
        Place::Index { base: local, .. } => {
            base(*local).map_or_default(|ty| projected(mir, ty, None))
        }
        Place::Global {
            base: global,
            projection,
        } => global_type(mir, *global).map_or_default(|ty| match projection {
            GlobalProjection::Field(field) => projected(mir, ty, Some(*field)),
            GlobalProjection::Index { .. } => projected(mir, ty, None),
        }),
    }
}

/// The type of the property `field`, or of an element, of a value of `ty`: in
/// a union, that of each arm.
fn projected(mir: &Mir, ty: TypeId, field: Option<Symbol>) -> Vec<TypeId> {
    match (mir.types.get(strip_optionals(mir, ty)), field) {
        (Some(Type::Class { name, .. }), Some(property)) => {
            if let Some(found) = record_field_type(mir, *name, property) {
                return vec![found];
            }
            std::iter::once(ty)
                .chain(property_types(mir, *name))
                .collect()
        }
        (Some(Type::List(element) | Type::Dict(_, element)), None) => vec![*element],
        (Some(Type::Union(arms)), _) => arms
            .iter()
            .flat_map(|arm| projected(mir, *arm, field))
            .collect(),
        _ => vec![ty],
    }
}

/// The types of the properties of the record type named `record`.
fn property_types(mir: &Mir, record: Symbol) -> impl Iterator<Item = TypeId> + use<> {
    record_fields(mir, record).into_iter().map(|field| field.ty)
}

/// The declared type of the module-level binding `global`.
fn global_type(mir: &Mir, global: u32) -> Option<TypeId> {
    let index = usize::try_from(global).ok()?;
    mir.globals.get(index).map(|found| found.ty)
}

#[cfg(test)]
thread_local! {
    /// How many types [`records_within`] has looked at.
    pub(crate) static TYPES_WALKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The records a value of one of `types` is or leads to, through containers and
/// the properties of records.
pub(crate) fn records_within(mir: &Mir, types: impl Iterator<Item = TypeId>) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    let mut seen = HashSet::new();
    let mut pending: Vec<TypeId> = types.collect();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty) {
            continue;
        }
        #[cfg(test)]
        TYPES_WALKED.with(|walked| walked.update(|so_far| so_far.saturating_add(1)));
        let Some(kind) = mir.types.get(ty) else {
            continue;
        };
        pending.extend(kind.children());
        if let Type::Class { name, .. } = kind
            && found.insert(*name)
        {
            pending.extend(record_fields(mir, *name).into_iter().map(|field| field.ty));
        }
    }
    found
}
