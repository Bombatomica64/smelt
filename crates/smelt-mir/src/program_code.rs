//! Which program code an operation may run, by its types.
//!
//! [`Runs`] names, for every operation, what it is given that may run code. This
//! module asks the types whether it does: a conversion only runs code for a value
//! that may bring a `toString`, a spread only for an object that may store a
//! getter.
//!
//! Every analysis that keeps a fact past an operation has to ask here. An operation
//! that one of them takes for quiet is a wrong result: in `pair(n, shape.area())`
//! the first argument is the old `n`, though `area` writes `n`.

use std::collections::{HashMap, HashSet, VecDeque};

use smelt_hir::{Language, PrimitiveCastOp, Symbol, Type, TypeId, TypeInterner};
use smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_TO_PRIMITIVE;

mod operations;

use crate::getter_names::{GetterNames, ReadKey};
use crate::getters::{Getters, makes_erased_getters, stores_getters};
use crate::{
    Callee, Constant, GlobalProjection, LocalDecl, LocalId, Mir, MirField, Operand, Place, Read,
    Rvalue, Statement, Terminator,
};
pub(crate) use operations::Runs;

/// How many types deep a value is searched for one that brings its own conversion.
const TYPE_DEPTH: usize = 8;

/// The types of one body.
#[derive(Debug, Clone, Copy)]
pub struct Scope<'mir> {
    /// The types of the program.
    pub types: &'mir TypeInterner,
    /// The locals of the body.
    pub locals: &'mir [LocalDecl],
    /// The language of the body.
    pub language: Language,
}

impl Scope<'_> {
    /// The declared type of `local`.
    fn local_ty(self, local: LocalId) -> Option<TypeId> {
        let position = usize::try_from(local.0).ok()?;
        self.locals.get(position).map(|decl| decl.ty)
    }
}

/// The property that `index` names.
fn index_key(at: Scope<'_>, index: &Operand) -> ReadKey {
    ReadKey::of_operand(at.types, index, |local| at.local_ty(local))
}

/// What a program declares that an operation can run without naming it.
#[derive(Debug)]
pub struct ProgramCode {
    /// Every member read that can run a getter.
    pub(crate) getters: Getters,
    /// The names of those that do more than answer a field.
    effects: GetterNames,
    /// Whether an erased record of the program can hold a getter.
    erased_getters: bool,
    /// Whether an object of the program can store a getter as its own property.
    stored_getters: bool,
    /// Every member a store to which can run a setter.
    setters: Getters,
    /// The names of these.
    setter_names: GetterNames,
    /// The declared type of every `(class or interface, field)`, inherited
    /// ones included.
    field_types: FieldTypes,
    /// See [`Mir::objects_convert_themselves`].
    objects_convert: bool,
    /// Classes and interfaces a value of which may convert itself to a primitive.
    converting_classes: HashSet<Symbol>,
    /// Classes an instance of which may answer a comparison itself.
    comparing_classes: HashSet<Symbol>,
}

impl ProgramCode {
    /// That of `mir`.
    #[must_use]
    pub fn of(mir: &Mir) -> Self {
        Self {
            getters: Getters::of_mir(mir),
            erased_getters: makes_erased_getters(mir),
            stored_getters: stores_getters(mir),
            setters: Getters::for_stores(mir),
            setter_names: mir.setter_names.clone(),
            effects: mir.declared_getters.clone(),
            field_types: field_types(mir),
            objects_convert: mir.objects_convert_themselves,
            converting_classes: classes_with(mir, converts),
            comparing_classes: classes_with(mir, compares),
        }
    }

    /// Whether `statement` may run program code: by its operation, by a getter it
    /// reads, or by the key it stores under.
    pub(crate) fn statement_may_run(&self, at: Scope<'_>, statement: &Statement) -> bool {
        if statement
            .value()
            .is_some_and(|value| self.operation_may_run(at, value))
        {
            return true;
        }
        let stores = match statement {
            Statement::AssignPlace { place, .. } => self.store_may_run(at, place),
            Statement::DictEntryUpdate { base, index, .. } => {
                self.is_own_key(at, index) || self.setter_may_run(at, *base, index_key(at, index))
            }
            Statement::Assign { .. } | Statement::StorageLive(_) => false,
        };
        if stores {
            return true;
        }
        let mut runs = false;
        statement.reads(|read| {
            runs |= matches!(read, Read::Operand(operand) if self.read_may_run(at, operand));
        });
        runs
    }

    /// Whether `terminator` may run program code.
    fn terminator_may_run(&self, at: Scope<'_>, terminator: &Terminator) -> bool {
        let itself = match terminator {
            Terminator::Call { callee, .. } => match callee {
                Callee::Builtin(_) => false,
                Callee::Op(value, _) => self.operation_may_run(at, value),
                Callee::Static(..) | Callee::Indirect(_) | Callee::BaseInit(_) => true,
            },
            Terminator::Await { .. } => true,
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => false,
        };
        let mut runs = itself;
        terminator.reads(|operand| runs |= self.read_may_run(at, operand));
        runs
    }

    /// Whether `statement` or `terminator` may run program code.
    #[must_use]
    pub fn site_may_run(
        &self,
        at: Scope<'_>,
        statement: Option<&Statement>,
        terminator: Option<&Terminator>,
    ) -> bool {
        statement.is_some_and(|it| self.statement_may_run(at, it))
            || terminator.is_some_and(|it| self.terminator_may_run(at, it))
    }

    /// Whether `operation` may run program code, apart from the getters that reading
    /// its operands runs.
    fn operation_may_run(&self, at: Scope<'_>, operation: &Rvalue) -> bool {
        Runs::by(operation).iter().any(|code| {
            if let Runs::Calls(called) = code {
                called.iter().any(|operand| may_be_callable(at, operand))
            } else {
                matches!(code, Runs::Invokes(..)) || self.is_run(at, operation, code)
            }
        })
    }

    /// Whether the types let `operation` run `code`, where that is not a function it
    /// names.
    pub(crate) fn is_run(&self, at: Scope<'_>, operation: &Rvalue, code: &Runs<'_>) -> bool {
        match code {
            Runs::Invokes(..) | Runs::Calls(_) => false,
            Runs::Converts(read) => {
                !self.converts_by_rule(at, operation)
                    && read
                        .iter()
                        .any(|operand| self.converts_in_source(at, operand))
            }
            Runs::Compares(read) => {
                !self.comparing_classes.is_empty()
                    && read
                        .iter()
                        .any(|operand| self.compares_in_source(at, operand))
            }
            // A `Map` takes its keys as they are.
            Runs::Names(object, key) => {
                let ty = self.operand_ty(at, object);
                let is_map = matches!(
                    ty.and_then(|known| at.types.get(known)),
                    Some(Type::JsMap(..))
                );
                !is_map && self.is_own_key(at, key)
            }
            Runs::OwnGetters(read) => self.stored_getters && self.is_object(at, read),
            Runs::Spreads(sources) => sources.iter().any(|source| {
                self.operand_ty(at, source)
                    .is_none_or(|ty| self.getters.spread_may_run(at.types, ty))
            }),
            Runs::Accessors(read) => self.erased_getters && self.is_object(at, read),
            Runs::Member(receiver, field) => self.operand_ty(at, receiver).is_none_or(|ty| {
                self.getters
                    .read_may_run(at.types, ty, ReadKey::Named(*field))
            }),
            Runs::Element(receiver, index) => {
                let key = index_key(at, index);
                self.operand_ty(at, receiver)
                    .is_none_or(|ty| self.getters.read_may_run(at.types, ty, key))
            }
            Runs::Anything => true,
        }
    }

    /// Whether reading `operand` may run a getter, or the conversion of a key.
    pub(crate) fn read_may_run(&self, at: Scope<'_>, operand: &Operand) -> bool {
        operand
            .place()
            .is_some_and(|place| self.key_runs_code(at, place) || self.getter_may_run(at, place))
    }

    /// Whether a store into `place` may run a setter, or the conversion of a key.
    pub(crate) fn store_may_run(&self, at: Scope<'_>, place: &Place) -> bool {
        self.key_runs_code(at, place)
            || read_key(at, place).is_some_and(|(base, key)| self.setter_may_run(at, base, key))
    }

    /// Whether the object in `base` may have a setter for `key`.
    fn setter_may_run(&self, at: Scope<'_>, base: LocalId, key: ReadKey) -> bool {
        self.setter_names.may_answer(key)
            && at
                .local_ty(base)
                .is_none_or(|ty| self.setters.read_may_run(at.types, ty, key))
    }

    /// Whether a read of `place` may run a getter that does more than answer a field
    /// (`return this.#size;`).
    pub(crate) fn getter_may_run(&self, at: Scope<'_>, place: &Place) -> bool {
        read_key(at, place).is_some_and(|(_, key)| self.effects.may_answer(key))
            && self.getter_may_answer(at, place)
    }

    /// Whether a getter of any kind may answer a read of `place`, which then is no
    /// field of the object.
    pub(crate) fn getter_may_answer(&self, at: Scope<'_>, place: &Place) -> bool {
        read_key(at, place).is_some_and(|(base, key)| {
            at.local_ty(base).is_some_and(|ty| {
                let is_record = matches!(at.types.get(ty), Some(Type::Dict(..)));
                (!is_record || self.erased_getters) && self.getters.read_may_run(at.types, ty, key)
            })
        })
    }

    /// The type of `operand`; `None` where it is not known.
    fn operand_ty(&self, at: Scope<'_>, operand: &Operand) -> Option<TypeId> {
        self.place_ty(at, operand.place()?)
    }

    /// Whether one of `operands` may be an object with properties of its own.
    fn is_object(&self, at: Scope<'_>, operands: &[&Operand]) -> bool {
        operands.iter().any(|operand| {
            operand.place().is_some_and(|place| {
                let ty = self.place_ty(at, place);
                !matches!(
                    ty.and_then(|known| at.types.get(known)),
                    Some(
                        Type::Bool
                            | Type::Int
                            | Type::PyInt
                            | Type::Float
                            | Type::FixedInt(_)
                            | Type::BigInt
                            | Type::String
                            | Type::PyStr
                            | Type::Symbol
                            | Type::PropKey
                            | Type::None(_)
                    )
                )
            })
        })
    }

    /// Whether comparing `operand` may run a comparison the source wrote.
    fn compares_in_source(&self, at: Scope<'_>, operand: &Operand) -> bool {
        operand.place().is_some_and(|place| {
            self.place_ty(at, place)
                .is_none_or(|known| type_runs(at.types, known, &self.comparing_classes, 0))
        })
    }

    /// Whether the conversion that `operation` makes runs no program code, whatever is
    /// converted. JavaScript calls nothing for a truth value, and for a text or a
    /// number only a member that some object of the program has. `JSON.stringify` calls
    /// `toJSON`, and Python's `bool(x)` may call `x.__bool__`.
    const fn converts_by_rule(&self, at: Scope<'_>, operation: &Rvalue) -> bool {
        matches!(at.language, Language::TypeScript)
            && (matches!(
                operation,
                Rvalue::PrimitiveCast {
                    op: PrimitiveCastOp::ToBool,
                    ..
                }
            ) || !self.objects_convert && !matches!(operation, Rvalue::JsonStringify { .. }))
    }

    /// Whether converting `operand` to a primitive may run a conversion the
    /// source wrote.
    fn converts_in_source(&self, at: Scope<'_>, operand: &Operand) -> bool {
        match operand {
            Operand::Const(_) => false,
            Operand::Copy(place) | Operand::Move(place) => self
                .place_ty(at, place)
                .is_none_or(|known| type_runs(at.types, known, &self.converting_classes, 0)),
        }
    }

    /// The declared type of the value `place` reads, when it has one.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only a type that holds values gives one to a read into it"
    )]
    pub(crate) fn place_ty(&self, at: Scope<'_>, place: &Place) -> Option<TypeId> {
        let base_ty = |base: &LocalId| at.local_ty(*base).and_then(|ty| at.types.get(ty));
        match place {
            Place::Local(local) => at.local_ty(*local),
            Place::Index { base, index, .. } => match base_ty(base)? {
                Type::List(item) | Type::Dict(_, item) => Some(*item),
                Type::Tuple(items) => {
                    if let Operand::Const(Constant::Int(position)) = **index {
                        let at = usize::try_from(position).ok()?;
                        items.get(at).copied()
                    } else {
                        None
                    }
                }
                _ => None,
            },
            Place::Field { base, field } => match base_ty(base)? {
                Type::Class { name, .. } => self.field_types.get(&(*name, *field)).copied(),
                Type::Dict(_, item) => Some(*item),
                _ => None,
            },
            Place::Global { .. } => None,
        }
    }

    /// Whether the key of `place` is an object that says itself which property it
    /// names. TypeScript lets no other object than an untyped one be a key.
    pub(crate) fn key_runs_code(&self, at: Scope<'_>, place: &Place) -> bool {
        let (Place::Index { index, .. }
        | Place::Global {
            projection: GlobalProjection::Index { index, .. },
            ..
        }) = place
        else {
            return false;
        };
        self.is_own_key(at, index)
    }

    /// Whether `key`, made the name of a property, may run a conversion the source
    /// wrote.
    fn is_own_key(&self, at: Scope<'_>, key: &Operand) -> bool {
        let Some(place) = key.place() else {
            return false;
        };
        let ty = self.place_ty(at, place);
        match ty.and_then(|known| at.types.get(known)) {
            Some(Type::Unknown) => true,
            Some(Type::Class { name, .. }) => {
                self.converting_classes.contains(name) || self.comparing_classes.contains(name)
            }
            _ => false,
        }
    }
}

/// Whether a value of type `ty`, or one it holds, may bring its own
/// conversion or comparison: a dynamic or generic value, or an instance of one
/// of `classes`, which have such a method in their hierarchy.
fn type_runs(types: &TypeInterner, ty: TypeId, classes: &HashSet<Symbol>, depth: usize) -> bool {
    let inner = |item: &TypeId| type_runs(types, *item, classes, depth.saturating_add(1));
    if depth > TYPE_DEPTH {
        return true;
    }
    match types.get(ty) {
        Some(
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::Variants(_)
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
            | Type::None(_)
            | Type::Never
            | Type::Function(_),
        ) => false,
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => inner(item),
        Some(Type::Dict(key, value) | Type::JsMap(key, value)) => inner(key) || inner(value),
        Some(Type::Tuple(items) | Type::Union(items)) => items.iter().any(inner),
        Some(Type::Class { name, .. }) => classes.contains(name),
        _ => true,
    }
}

/// Whether `operand` may hold a function value: anything but a scalar,
/// a string or a collection.
pub(crate) fn may_be_callable(at: Scope<'_>, operand: &Operand) -> bool {
    let Some(local) = operand.local() else {
        return false;
    };
    !matches!(
        at.local_ty(local).and_then(|ty| at.types.get(ty)),
        Some(
            Type::Bool
                | Type::Int
                | Type::PyInt
                | Type::Float
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::String
                | Type::Variants(_)
                | Type::PyStr
                | Type::Symbol
                | Type::PropKey
                | Type::None(_)
                | Type::List(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Tuple(_)
        )
    )
}

/// The local `place` reads a property of, and the property; `None` for another place.
fn read_key(at: Scope<'_>, place: &Place) -> Option<(LocalId, ReadKey)> {
    match place {
        Place::Field { base, field } => Some((*base, ReadKey::Named(*field))),
        Place::Index { base, index, .. } => Some((*base, index_key(at, index))),
        Place::Local(_) | Place::Global { .. } => None,
    }
}

/// The type of each field, by class or interface and field name.
type FieldTypes = HashMap<(Symbol, Symbol), TypeId>;

/// The fields a class or an interface declares, and what it extends.
type FieldsAndBases<'mir> = (&'mir [MirField], Vec<Symbol>);

/// The declared type of each field, by class or interface and field name. An
/// inherited field has the type that the nearest base declares.
fn field_types(mir: &Mir) -> FieldTypes {
    let classes = mir
        .classes
        .iter()
        .map(|class| (class.name, (class.fields.as_slice(), class.program_bases())));
    let interfaces = mir.interfaces.iter().map(|interface| {
        let parents = interface.extends.iter().map(|heritage| heritage.parent);
        (
            interface.name,
            (interface.fields.as_slice(), parents.collect()),
        )
    });
    let declared: HashMap<Symbol, FieldsAndBases<'_>> = classes.chain(interfaces).collect();
    let mut found = HashMap::new();
    for owner in declared.keys() {
        let mut seen = HashSet::new();
        let mut open = VecDeque::from([*owner]);
        while let Some(name) = open.pop_front() {
            if !seen.insert(name) {
                continue;
            }
            if let Some((fields, bases)) = declared.get(&name) {
                for field in *fields {
                    found.entry((*owner, field.name)).or_insert(field.ty);
                }
                open.extend(bases);
            }
        }
    }
    found
}

/// Whether JavaScript makes an object a primitive with its member `name`.
pub(crate) fn makes_primitive(name: &str) -> bool {
    matches!(name, "toString" | "valueOf" | SMELT_SYMBOL_TO_PRIMITIVE)
}

/// Whether JavaScript or Python converts an object with its member `name`.
fn converts(name: &str) -> bool {
    makes_primitive(name) || matches!(name, "toJSON" | "__str__" | "__repr__" | "__format__")
}

/// Whether Python compares or looks up an object with its member `name`.
fn compares(name: &str) -> bool {
    matches!(
        name,
        "__eq__" | "__ne__" | "__lt__" | "__le__" | "__gt__" | "__ge__" | "__hash__"
    )
}

/// The classes and interfaces a value of which may run source code by a member that
/// `counts`: each class that declares one (a method, or a property holding one) and
/// every class related to one by inheritance, since a value of a base type may be
/// an instance of the class below it. An interface does not tell what else its
/// objects have, so each counts where a class or an object type declares one.
fn classes_with(mir: &Mir, counts: fn(&str) -> bool) -> HashSet<Symbol> {
    let named = |name: Symbol| mir.symbols.source(name).is_some_and(counts);
    let mut found: HashSet<Symbol> = mir
        .classes
        .iter()
        .filter(|class| {
            class.fields.iter().any(|field| named(field.name))
                || class.descriptors.iter().any(|it| named(it.name))
                || class.abstract_methods.iter().any(|sig| named(sig.name))
                || class.methods.iter().any(|method| {
                    usize::try_from(method.0)
                        .ok()
                        .and_then(|position| mir.functions.get(position))
                        .is_none_or(|function| named(function.name))
                })
        })
        .map(|class| class.name)
        .collect();
    loop {
        let before = found.len();
        for class in &mir.classes {
            let parents = || {
                class
                    .base
                    .iter()
                    .chain(&class.extra_bases)
                    .chain(&class.implements)
            };
            if found.contains(&class.name) {
                found.extend(parents());
            } else if parents().any(|parent| found.contains(parent)) {
                found.insert(class.name);
            }
        }
        if found.len() == before {
            break;
        }
    }
    let of_objects = mir.interfaces.iter().any(|interface| {
        interface.fields.iter().any(|field| named(field.name))
            || interface.methods.iter().any(|sig| named(sig.name))
    });
    if of_objects || !found.is_empty() {
        found.extend(mir.interfaces.iter().map(|interface| interface.name));
    }
    found
}
