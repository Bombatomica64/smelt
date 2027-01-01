//! Which optional record fields store their key presence: a whole-program fact.
//!
//! JavaScript tells `{}` from `{ type: undefined }` only through constructs
//! that look at keys: `in`, `Object.keys`/`entries`/`values`, a spread or rest
//! pattern, `hasOwnProperty`/`Object.hasOwn`, `for…in`, and `JSON.stringify`
//! with a replacer. A plain read answers `undefined` for both. So an optional
//! field keeps the `Option<T>` storage (the hand-port default for `T |
//! undefined`) unless the program observes its presence; then it is stored as
//! a three-state presence value (absent, present `undefined`, present value),
//! see `docs/design/optional-field-presence.md`.
//!
//! Every such construct is one MIR operation ([`observation_of`]): a key
//! test (`DictContainsKey`: `in`, `hasOwnProperty`, `Object.hasOwn`,
//! `Reflect.has`), a key projection (`DictProjection`: `Object.keys`,
//! `values`, `entries`, `for…in`), an entry copy (`DictAssign`, `DictUpdate`,
//! `DictCopy`, `CallableObjectAssign`: spreads, rest patterns,
//! `Object.assign`), a typed spread (`RecordSpread`), a deep copy
//! (`StructuredClone`) and `JsonStringify` with a replacer function. The pass
//! reads the static type of the value each one observes:
//!
//! - a value whose type names records (a record, a union of records, an
//!   optional of either) marks those records' optional fields: the one the
//!   construct tests (`'type' in v`), or every one when it enumerates keys;
//! - a value whose type is erased (`unknown`, a type parameter, a dictionary)
//!   observes whatever reaches it, so it marks, by the same key rule, the
//!   optional fields of every record whose values reach an erased slot
//!   somewhere in the program ([`records_reaching_erased_slots`]), and of the
//!   records nested in them, which their erased form carries too.
//!
//! A field no observation reaches keeps `Option<T>`; the pass never adds the
//! presence storage on its own.
//!
//! Requirements: every `(record, field)` pair whose presence some construct
//! of the program can observe at run time is in the result (a missing pair
//! answers `{}` for `{ type: undefined }` at that construct).
//!
//! A class instance owns its declared fields from its construction on, those
//! without a value too, so its fields need the storage only where the program
//! can `delete` one: a class field that admits `undefined` and whose name some
//! `delete` spells, on anything but a dictionary (the instance can be behind a
//! view or an erased value there).

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use smelt_hir::{Absence, DictProjectionOp, Symbol, Type, TypeId};

use crate::{
    BasicBlock, Callee, LocalDecl, LocalId, Mir, MirInterface, Operand, Place, Rvalue, Statement,
    Terminator,
};

/// How far type walks recurse; deeper record nesting is left unmarked.
const MAX_DEPTH: usize = 16;

/// The keys observed through erased values: every key, or only these.
#[derive(Debug, Default)]
struct ErasedKeys {
    /// Some erased observation enumerates keys or tests a non-literal one.
    every: bool,
    /// The literal keys erased observations test.
    keys: BTreeSet<String>,
}

impl ErasedKeys {
    /// Whether no erased observation exists.
    fn is_empty(&self) -> bool {
        !self.every && self.keys.is_empty()
    }
}

/// One construct that observes which keys a value carries.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Observation {
    /// The static type of the observed value.
    receiver: TypeId,
    /// The one property the construct tests, in source spelling; `None`
    /// when it enumerates every key or tests a key that is not a literal.
    key: Option<String>,
    /// Whether the construct also sees the keys of every record nested in
    /// the value (a replacer called at every depth, a deep copy).
    deep: bool,
}

/// Whether `class` descends from a class the program does not declare, an
/// `Error` or a `DOMException` say, whose own properties it did not name.
#[must_use]
pub fn has_built_in_base(mir: &Mir, class: &crate::MirClass) -> bool {
    let mut base = class.base;
    for _ in 0..=mir.classes.len() {
        let Some(name) = base else {
            return false;
        };
        let Some(parent) = mir.classes.iter().find(|parent| parent.name == name) else {
            return true;
        };
        base = parent.base;
    }
    false
}

/// The `(record, field)` pairs whose key presence some construct of `mir`
/// observes, sorted by symbol id and without duplicates.
#[must_use]
pub fn observed_fields(mir: &Mir) -> Vec<(Symbol, Symbol)> {
    let program = Program::new(mir);
    let mut observations = Vec::new();
    let mut deleted = BTreeSet::new();
    let mut deleted_untyped = ErasedKeys::default();
    let functions = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks));
    let closures = mir
        .closures
        .iter()
        .map(|closure| (&closure.locals, &closure.blocks));
    for (locals, blocks) in functions.chain(closures) {
        for block in blocks {
            for statement in &block.statements {
                if let Statement::Assign { value, .. } = statement {
                    program.observation_of(locals, value, &mut observations);
                    deleted.extend(program.deleted_property(locals, value));
                    program.untyped_deletion(locals, value, &mut deleted_untyped);
                }
            }
            if let Some(Terminator::Call {
                callee: Callee::Op(rvalue, _),
                ..
            }) = &block.terminator
            {
                program.observation_of(locals, rvalue, &mut observations);
                deleted.extend(program.deleted_property(locals, rvalue));
                program.untyped_deletion(locals, rvalue, &mut deleted_untyped);
            }
        }
    }
    let mut marked = BTreeSet::new();
    let mut erased = ErasedKeys::default();
    let mut unique = HashSet::new();
    for observation in observations {
        if !unique.insert((
            observation.receiver,
            observation.key.clone(),
            observation.deep,
        )) {
            continue;
        }
        // An error made without a `cause` has none, whatever type it is asked through.
        if observation.key.as_deref().is_none_or(|key| key == "cause") {
            for class in mir
                .classes
                .iter()
                .filter(|class| has_built_in_base(mir, class))
            {
                let cause = class.fields.iter().find(|field| {
                    program.source_name(field.name) == Some("cause")
                        && program.admits_undefined(field)
                });
                marked.extend(cause.map(|field| (class.name.0, field.name.0)));
            }
        }
        let mut records = Vec::new();
        let erased_receiver = if observation.deep {
            records.extend(program.nested_records(observation.receiver).iter().copied());
            program.holds_erased_slot(observation.receiver)
        } else {
            program.collect_receiver_records(observation.receiver, &mut records, 0)
        };
        for record in records {
            program.mark(record, observation.key.as_deref(), &mut marked);
        }
        if erased_receiver {
            match observation.key {
                Some(key) => {
                    erased.keys.insert(key);
                }
                None => erased.every = true,
            }
        }
    }
    // A record loses the key a `delete` through an untyped value names.
    erased.every |= deleted_untyped.every;
    erased.keys.extend(deleted_untyped.keys);
    if !erased.is_empty() {
        for record in program.records_reaching_erased_slots() {
            if erased.every {
                program.mark(record, None, &mut marked);
            } else {
                for key in &erased.keys {
                    program.mark(record, Some(key), &mut marked);
                }
            }
        }
    }
    for class in &mir.classes {
        marked.extend(
            class
                .fields
                .iter()
                .filter(|field| {
                    program.admits_undefined(field)
                        && program.source_name(field.name).is_some_and(|name| {
                            (deleted_untyped.every || deleted.contains(name))
                                && !(matches!(name, "stack" | "cause")
                                    && has_built_in_base(mir, class))
                        })
                })
                .map(|field| (class.name.0, field.name.0)),
        );
    }
    along_inheritance(mir, marked)
}

/// `marked` with every class that has one of its fields in common with a marked one.
///
/// A class stores an inherited field in its base's record, so the two read and write
/// one slot. Sorted by symbol id and without duplicates.
#[must_use]
pub fn along_inheritance(mir: &Mir, mut marked: BTreeSet<(u32, u32)>) -> Vec<(Symbol, Symbol)> {
    let classes: HashMap<Symbol, &crate::MirClass> = mir
        .classes
        .iter()
        .map(|class| (class.name, class))
        .collect();
    // The class highest up that declares `field`, which stores it.
    let storing = |class: Symbol, field: Symbol| {
        let mut found = None;
        let mut seen = HashSet::new();
        let mut next = classes.get(&class);
        while let Some(level) = next
            && seen.insert(level.name)
        {
            if level.fields.iter().any(|own| own.name == field) {
                found = Some(level.name);
            }
            next = level.base.and_then(|base| classes.get(&base));
        }
        found
    };
    let slots: BTreeSet<(u32, u32)> = marked
        .iter()
        .filter_map(|(class, field)| Some((*field, storing(Symbol(*class), Symbol(*field))?.0)))
        .collect();
    let names: BTreeSet<u32> = slots.iter().map(|(field, _)| *field).collect();
    for class in &mir.classes {
        marked.extend(
            names
                .iter()
                .filter(|field| {
                    storing(class.name, Symbol(**field))
                        .is_some_and(|owner| slots.contains(&(**field, owner.0)))
                })
                .map(|field| (class.name.0, *field)),
        );
    }
    marked
        .into_iter()
        .map(|(record, field)| (Symbol(record), Symbol(field)))
        // An accessor field's own storage tells an absent key apart.
        .filter(|field| !mir.accessor_fields.contains(field))
        .collect()
}

/// [`Program::nested_records`] memoized per type.
type NestedRecords = HashMap<TypeId, Rc<[Symbol]>>;

/// The program the pass reads, with its record table and memoized type
/// walks.
struct Program<'a> {
    /// The program.
    mir: &'a Mir,
    /// Every record type (object shape) by name.
    records: HashMap<Symbol, &'a MirInterface>,
    /// Every function's parameter types.
    params: HashMap<crate::FuncId, Vec<TypeId>>,
    /// [`Program::nested_records`], per type.
    nested: RefCell<NestedRecords>,
    /// [`Program::holds_erased_slot`], per type.
    erased: RefCell<HashMap<TypeId, bool>>,
}

impl<'a> Program<'a> {
    /// Index `mir`'s records.
    fn new(mir: &'a Mir) -> Self {
        Self {
            mir,
            records: mir
                .interfaces
                .iter()
                .map(|interface| (interface.name, interface))
                .collect(),
            params: mir
                .functions
                .iter()
                .map(|function| {
                    let params = function
                        .params
                        .iter()
                        .filter_map(|param| local_ty(&function.locals, *param))
                        .collect();
                    (function.id, params)
                })
                .collect(),
            nested: RefCell::default(),
            erased: RefCell::default(),
        }
    }

    /// Append the key observations operation `value` makes.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the key-observing operations matter; every other operation observes nothing"
    )]
    fn observation_of(&self, locals: &[LocalDecl], rvalue: &Rvalue, out: &mut Vec<Observation>) {
        let mut observe = |operand: &Operand, key: Option<String>, deep: bool| {
            if let Some(receiver) = self.operand_ty(locals, operand) {
                out.push(Observation {
                    receiver,
                    key,
                    deep,
                });
            }
        };
        match rvalue {
            Rvalue::DictContainsKey { dict, key, .. } => {
                let literal = if let Operand::Const(crate::Constant::String(text)) = key {
                    Some(text.clone())
                } else {
                    None
                };
                observe(dict, literal, false);
            }
            Rvalue::EnumeratedKeyKept { object, .. } => observe(object, None, false),
            Rvalue::DictProjection { op, dict } => {
                if !matches!(op, DictProjectionOp::FromEntries) {
                    observe(dict, None, false);
                }
            }
            Rvalue::DictAssign {
                target, sources, ..
            } => {
                observe(target, None, false);
                for source in sources {
                    observe(source, None, false);
                }
            }
            Rvalue::DictUpdate { dict, other } => {
                observe(dict, None, false);
                observe(other, None, false);
            }
            Rvalue::DictCopy { dict } => observe(dict, None, false),
            Rvalue::CallableObjectAssign { spreads, .. } => {
                for source in spreads {
                    observe(source, None, false);
                }
            }
            Rvalue::RecordSpread { copies, .. } => {
                for (field, source) in copies {
                    let key = self.source_name(*field).map(str::to_owned);
                    observe(source, key, false);
                }
            }
            Rvalue::StructuredClone { operand, .. } => observe(operand, None, true),
            Rvalue::JsonStringify {
                value,
                replacer: Some(replacer),
            } => {
                if matches!(
                    self.operand_ty(locals, replacer)
                        .and_then(|ty| self.mir.types.get(ty)),
                    Some(Type::Function(_))
                ) {
                    observe(value, None, true);
                }
            }
            _ => {}
        }
    }

    /// The static type of the value `operand` reads: a local, or a field of
    /// a record local.
    fn operand_ty(&self, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
        match operand {
            Operand::Copy(place) | Operand::Move(place) => match place {
                Place::Local(local) => local_ty(locals, *local),
                Place::Field { base, field } => {
                    self.record_field_ty(self.strip_optional(local_ty(locals, *base)?), *field)
                }
                Place::Index { .. } | Place::Global { .. } => None,
            },
            Operand::Const(_) => None,
        }
    }

    /// `ty` with every `Optional` layer removed.
    fn strip_optional(&self, mut ty: TypeId) -> TypeId {
        while let Some(Type::Optional(inner, _)) = self.mir.types.get(ty) {
            ty = *inner;
        }
        ty
    }

    /// Mark the optional fields of record `record` that an observation of
    /// `key` (every key when `None`) sees.
    fn mark(&self, record: Symbol, key: Option<&str>, marked: &mut BTreeSet<(u32, u32)>) {
        let Some(interface) = self.records.get(&record) else {
            return;
        };
        for field in &interface.fields {
            if !self.is_absent_capable(field) {
                continue;
            }
            if key.is_none_or(|wanted| self.source_name(field.name) == Some(wanted)) {
                marked.insert((record.0, field.name.0));
            }
        }
    }

    /// Whether `field` is an optional property (`f?: T`) whose value admits
    /// `undefined`, so a value of its record may lack the key.
    fn is_absent_capable(&self, field: &crate::MirField) -> bool {
        field.optional && self.admits_undefined(field)
    }

    /// Whether the value of `field` admits `undefined`.
    fn admits_undefined(&self, field: &crate::MirField) -> bool {
        matches!(
            self.mir.types.get(field.ty),
            Some(Type::Optional(_, Absence::Undefined))
        )
    }

    /// The property `rvalue` deletes, when it is a `delete` of a named one and
    /// not of a dictionary's entry.
    fn deleted_property<'r>(&self, locals: &[LocalDecl], rvalue: &'r Rvalue) -> Option<&'r str> {
        let Rvalue::DictRemoveKey {
            dict,
            key: Operand::Const(crate::Constant::String(key)),
        } = rvalue
        else {
            return None;
        };
        let entry = self.operand_ty(locals, dict).is_some_and(|ty| {
            matches!(
                self.mir.types.get(ty),
                Some(Type::Dict(..) | Type::JsMap(..))
            )
        });
        (!entry).then_some(key.as_str())
    }

    /// Adds the key `rvalue` deletes from an untyped value, if it does.
    fn untyped_deletion(&self, locals: &[LocalDecl], rvalue: &Rvalue, keys: &mut ErasedKeys) {
        let Rvalue::DictRemoveKey { dict, key } = rvalue else {
            return;
        };
        let untyped = self.operand_ty(locals, dict).is_some_and(|ty| {
            matches!(
                self.mir.types.get(ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
        });
        if !untyped {
            return;
        }
        if let Operand::Const(crate::Constant::String(name)) = key {
            keys.keys.insert(name.clone());
        } else {
            keys.every = true;
        }
    }

    /// The JavaScript spelling of the property `name`.
    fn source_name(&self, name: Symbol) -> Option<&'a str> {
        self.mir
            .names
            .get(name)
            .or_else(|| self.mir.symbols.get(name))
    }

    /// Collect the records an observation of a value of type `ty` sees the
    /// own keys of; answer whether the value may also be erased (its records
    /// only known by flow).
    fn collect_receiver_records(
        &self,
        ty: TypeId,
        records: &mut Vec<Symbol>,
        depth: usize,
    ) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => {
                if self.records.contains_key(name) {
                    records.push(*name);
                }
                false
            }
            Some(Type::Optional(inner, _)) => {
                self.collect_receiver_records(*inner, records, depth.saturating_add(1))
            }
            Some(Type::Union(arms)) => arms.iter().fold(false, |erased, arm| {
                self.collect_receiver_records(*arm, records, depth.saturating_add(1)) | erased
            }),
            other => is_erased_type(other),
        }
    }

    /// Whether a value of type `ty` holds, at any depth of its element
    /// types, an erased slot. A record's own fields are not looked into (a
    /// record value is converted as a whole where it meets one), nor a
    /// function signature.
    fn holds_erased_slot(&self, ty: TypeId) -> bool {
        if let Some(found) = self.erased.borrow().get(&ty) {
            return *found;
        }
        let found = self.holds_erased_slot_at(ty, 0);
        self.erased.borrow_mut().insert(ty, found);
        found
    }

    /// [`Self::holds_erased_slot`] at recursion depth `depth`.
    fn holds_erased_slot_at(&self, ty: TypeId, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let found = self.mir.types.get(ty);
        if is_erased_type(found) {
            return true;
        }
        match found {
            Some(Type::Class { .. } | Type::Function(_)) | None => false,
            Some(other) => other
                .children()
                .any(|child| self.holds_erased_slot_at(child, depth.saturating_add(1))),
        }
    }

    /// Every record a value of type `ty` holds at any depth: its own, those
    /// of its elements and arms, and those of the fields of each record.
    fn nested_records(&self, ty: TypeId) -> Rc<[Symbol]> {
        if let Some(found) = self.nested.borrow().get(&ty) {
            return Rc::clone(found);
        }
        let mut records = Vec::new();
        self.collect_nested_records(ty, &mut records, &mut HashSet::new(), 0);
        let found: Rc<[Symbol]> = records.into();
        self.nested.borrow_mut().insert(ty, Rc::clone(&found));
        found
    }

    /// The walk behind [`Self::nested_records`].
    fn collect_nested_records(
        &self,
        ty: TypeId,
        records: &mut Vec<Symbol>,
        seen: &mut HashSet<TypeId>,
        depth: usize,
    ) {
        if depth > MAX_DEPTH || !seen.insert(ty) {
            return;
        }
        match self.mir.types.get(ty) {
            Some(Type::Class { name, args }) => {
                if let Some(interface) = self.records.get(name) {
                    records.push(*name);
                    for field in &interface.fields {
                        self.collect_nested_records(
                            field.ty,
                            records,
                            seen,
                            depth.saturating_add(1),
                        );
                    }
                }
                for arg in args {
                    self.collect_nested_records(*arg, records, seen, depth.saturating_add(1));
                }
            }
            Some(Type::Function(_)) | None => {}
            Some(other) => {
                for child in other.children() {
                    self.collect_nested_records(child, records, seen, depth.saturating_add(1));
                }
            }
        }
    }

    /// Whether a value of type `ty` holds a record at any depth.
    fn names_record(&self, ty: TypeId) -> bool {
        !self.nested_records(ty).is_empty()
    }

    /// The declared type of field `field` of the record type `ty`.
    fn record_field_ty(&self, ty: TypeId, field: Symbol) -> Option<TypeId> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return None;
        };
        self.records
            .get(name)?
            .fields
            .iter()
            .find(|candidate| candidate.name == field)
            .map(|candidate| candidate.ty)
    }

    /// The declared type of the property spelled `key` of the record type
    /// `ty`.
    fn record_property_ty(&self, ty: TypeId, key: &str) -> Option<TypeId> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return None;
        };
        self.records
            .get(name)?
            .fields
            .iter()
            .find(|field| self.source_name(field.name) == Some(key))
            .map(|field| field.ty)
    }

    /// Every record whose values reach an erased slot (`unknown`, a type
    /// parameter, a dictionary, or a container of one), with the records
    /// nested in them.
    ///
    /// A flow is a value handed to a slot: an assignment to a local, an
    /// argument against the callee's parameter, a returned value against
    /// the body's return type, a record literal's property against its
    /// declared type, a thrown value (caught as `unknown`), and a value read
    /// by any other operation that also involves an erased type (a push into
    /// an `unknown[]`, a conversion to `unknown`). The scan is
    /// flow-insensitive and only over-approximates: a record it names may
    /// take the presence storage without needing it, never the reverse for
    /// the flows it models.
    fn records_reaching_erased_slots(&self) -> Vec<Symbol> {
        let mut sources = HashSet::new();
        let mut flow = |source: TypeId| {
            sources.insert(source);
        };
        for function in &self.mir.functions {
            self.scan_body(
                &function.locals,
                &function.blocks,
                function.return_ty,
                &mut flow,
            );
        }
        for closure in &self.mir.closures {
            self.scan_body(
                &closure.locals,
                &closure.blocks,
                closure.return_ty,
                &mut flow,
            );
        }
        let reaching: BTreeSet<u32> = sources
            .into_iter()
            .flat_map(|source| self.nested_records(source).to_vec())
            .map(|record| record.0)
            .collect();
        reaching.into_iter().map(Symbol).collect()
    }

    /// Report through `flow` the type of every value one body hands to an
    /// erased slot.
    fn scan_body(
        &self,
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
        return_ty: TypeId,
        flow: &mut impl FnMut(TypeId),
    ) {
        for block in blocks {
            for statement in &block.statements {
                self.scan_statement(locals, statement, flow);
            }
            let Some(terminator) = &block.terminator else {
                continue;
            };
            match terminator {
                Terminator::Call { .. } => self.scan_call(locals, terminator, flow),
                Terminator::Return(operand) => {
                    if self.holds_erased_slot(return_ty)
                        && let Some(source) = whole_local_ty(locals, operand)
                    {
                        flow(source);
                    }
                }
                // A thrown value is caught as `unknown`.
                Terminator::Throw(operand) => {
                    if let Some(source) = whole_local_ty(locals, operand) {
                        flow(source);
                    }
                }
                Terminator::Goto(_)
                | Terminator::Await { .. }
                | Terminator::Switch { .. }
                | Terminator::Match { .. } => {}
            }
        }
    }

    /// Report the record-holding values one call hands to an erased slot.
    fn scan_call(
        &self,
        locals: &[LocalDecl],
        terminator: &Terminator,
        flow: &mut impl FnMut(TypeId),
    ) {
        let Terminator::Call {
            callee, args, dest, ..
        } = terminator
        else {
            return;
        };
        let declared: Option<Vec<TypeId>> = match callee {
            Callee::Static(id, _) | Callee::BaseInit(id) => self.params.get(id).cloned(),
            Callee::Indirect(function) => {
                match whole_local_ty(locals, function).and_then(|ty| self.mir.types.get(ty)) {
                    Some(Type::Function(signature)) => Some(signature.params.clone()),
                    _ => None,
                }
            }
            Callee::Builtin(_) | Callee::Op(..) => None,
        };
        if let Some(params) = declared {
            for (arg, param) in args.iter().zip(params) {
                if self.holds_erased_slot(param)
                    && let Some(source) = whole_local_ty(locals, arg)
                {
                    flow(source);
                }
            }
            return;
        }
        // An operation or builtin with no declared parameters: any record it
        // reads next to an erased type is handed to that type.
        let mut sources = Vec::new();
        let mut beside = local_ty(locals, *dest).is_some_and(|ty| self.holds_erased_slot(ty));
        let mut visit = |operand: &Operand| match whole_local_ty(locals, operand) {
            Some(ty) if self.names_record(ty) => sources.push(ty),
            Some(ty) => beside |= self.holds_erased_slot(ty),
            None => {}
        };
        terminator.reads(&mut visit);
        if let Callee::Op(rvalue, _) = callee {
            rvalue.reads(&mut visit);
        }
        if beside {
            sources.into_iter().for_each(flow);
        }
    }

    /// Report the record-holding values one statement hands to an erased
    /// slot.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "assignments of a use, a struct and a record literal have their own slot rule; every other statement takes the shared rule below"
    )]
    fn scan_statement(
        &self,
        locals: &[LocalDecl],
        statement: &Statement,
        flow: &mut impl FnMut(TypeId),
    ) {
        let erased = |ty: TypeId| self.holds_erased_slot(ty);
        match statement {
            Statement::Assign {
                dest,
                value: Rvalue::Use(operand),
            } => {
                if let (Some(slot), Some(source)) =
                    (local_ty(locals, *dest), whole_local_ty(locals, operand))
                    && erased(slot)
                {
                    flow(source);
                }
                return;
            }
            // A record literal's property lands in the slot its key declares.
            Statement::Assign {
                dest,
                value: Rvalue::Struct { fields, .. },
            } => {
                if let Some(record_ty) = local_ty(locals, *dest) {
                    for (field, operand) in fields {
                        if let (Some(slot), Some(source)) = (
                            self.record_field_ty(record_ty, *field),
                            whole_local_ty(locals, operand),
                        ) && erased(slot)
                        {
                            flow(source);
                        }
                    }
                }
            }
            Statement::Assign {
                dest,
                value: Rvalue::Dict(entries),
            } => {
                if let Some(record_ty) = local_ty(locals, *dest) {
                    for (entry_key, operand) in entries {
                        let Operand::Const(crate::Constant::String(key)) = entry_key else {
                            continue;
                        };
                        if let (Some(slot), Some(source)) = (
                            self.record_property_ty(record_ty, key),
                            whole_local_ty(locals, operand),
                        ) && erased(slot)
                        {
                            flow(source);
                        }
                    }
                }
            }
            _ => {}
        }
        // Any other operation: a record it reads beside an erased type (its
        // destination, the container it stores into, another operand) is
        // handed to that type.
        let mut sources = Vec::new();
        let mut beside = match statement {
            Statement::Assign { dest, .. } => local_ty(locals, *dest).is_some_and(erased),
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => false,
        };
        statement.reads(|read| {
            let ty = match read {
                crate::Read::Base(local) => local_ty(locals, local),
                crate::Read::Operand(operand) => {
                    let whole = whole_local_ty(locals, operand);
                    if let Some(record_ty) = whole
                        && self.names_record(record_ty)
                    {
                        sources.push(record_ty);
                        return;
                    }
                    whole
                }
            };
            beside |= ty.is_some_and(erased);
        });
        if beside {
            sources.into_iter().for_each(flow);
        }
    }
}

/// Whether `ty` is a type whose values are only known at run time: what a
/// record value reaching it is converted to (`unknown`, a type parameter, a
/// dictionary).
const fn is_erased_type(ty: Option<&Type>) -> bool {
    matches!(
        ty,
        Some(Type::Unknown | Type::TypeParam { .. } | Type::Dict(..) | Type::IndexedAccess { .. })
    )
}

/// The declared type of local `local`.
fn local_ty(locals: &[LocalDecl], local: LocalId) -> Option<TypeId> {
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .map(|decl| decl.ty)
}

/// The type of the value `operand` reads, when it reads a whole local.
fn whole_local_ty(locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = operand {
        local_ty(locals, *local)
    } else {
        None
    }
}
