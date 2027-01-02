//! Which program code an operation may run, by its types.
//!
//! [`Runs`] names, for every operation, what it is given that may run code.
//! [`CodeRules`] asks the types whether it does: a conversion only runs code for a
//! value that may bring a `toString`, a spread only for an object that may store a
//! getter. The lowering asks it about HIR, for the order of evaluation, and
//! [`ProgramCode`] about MIR.
//!
//! Every analysis that keeps a fact past an operation has to ask here. An operation
//! that one of them takes for quiet is a wrong result: in `pair(n, shape.area())`
//! the first argument is the old `n`, though `area` writes `n`.

use std::collections::{HashMap, HashSet, VecDeque};

use smelt_hir::{Language, Runs, Symbol, Type, TypeId, TypeInterner};

mod operations;
pub(crate) mod rules;

use crate::getter_names::{GetterNames, ReadKey};
use crate::getters::Getters;
use crate::{
    Callee, Constant, GlobalProjection, LocalDecl, LocalId, Mir, MirField, Operand, Place, Read,
    Rvalue, Statement, Terminator,
};
pub(crate) use rules::{CodeRules, Given, Values, makes_primitive};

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
    /// What its types let an operation run.
    rules: CodeRules,
    /// The names of the getters that do more than answer a field.
    effects: GetterNames,
    /// Every member a store to which can run a setter.
    setters: Getters,
    /// The names of these.
    setter_names: GetterNames,
    /// The declared type of every `(class or interface, field)`, inherited
    /// ones included.
    field_types: FieldTypes,
}

/// The operands of one body of MIR.
#[derive(Clone, Copy)]
struct Operands<'a> {
    /// The body.
    at: Scope<'a>,
    /// The types of its fields.
    code: &'a ProgramCode,
}

impl Values<Operand> for Operands<'_> {
    fn types(&self) -> &TypeInterner {
        self.at.types
    }

    fn language(&self) -> Language {
        self.at.language
    }

    fn given(&self, operand: &Operand) -> Given {
        operand.place().map_or(Given::Constant, |place| {
            self.code
                .place_ty(self.at, place)
                .map_or(Given::Unknown, Given::Typed)
        })
    }

    fn key(&self, index: &Operand) -> ReadKey {
        index_key(self.at, index)
    }
}

impl ProgramCode {
    /// That of `mir`.
    #[must_use]
    pub fn of(mir: &Mir) -> Self {
        Self {
            rules: CodeRules::of_mir(mir),
            setters: Getters::for_stores(mir),
            setter_names: mir.setter_names.clone(),
            effects: mir.declared_getters.clone(),
            field_types: field_types(mir),
        }
    }

    /// Every member read that can run a getter.
    pub(crate) const fn getters(&self) -> &Getters {
        &self.rules.getters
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
        let values = Operands { at, code: self };
        operation
            .runs()
            .iter()
            .any(|code| self.rules.may_run(&values, code))
    }

    /// Whether the types let an operation in `at` run `code`.
    pub(crate) fn may_run(&self, at: Scope<'_>, code: &Runs<'_, Operand>) -> bool {
        self.rules.may_run(&Operands { at, code: self }, code)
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
                (!is_record || self.rules.erased_getters)
                    && self.rules.getters.read_may_run(at.types, ty, key)
            })
        })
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
                // A character of a text is a text.
                Type::String | Type::PyStr => at.local_ty(*base),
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
        self.rules.is_own_key(&Operands { at, code: self }, key)
    }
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
