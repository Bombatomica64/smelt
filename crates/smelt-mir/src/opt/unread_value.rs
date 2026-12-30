//! Drops an assignment nothing reads, when computing its value does nothing
//! else.
//!
//! ```ts
//! class Pool {
//!   async acquire() { await this.semaphore.acquire(); }  // %1 = copy this.semaphore, never read
//! }
//! ```
//!
//! Lowering binds a value to a temporary before it knows whether anything reads
//! it, and the other passes leave a copy behind when they forward its source.
//! Each costs a clone.
//!
//! [`super::MoveOnLastUse`] calls this, since both ask which locals are live.
//!
//! # What is unread
//!
//! The local is not live after the assignment: no path from there reads it
//! before writing it again. Liveness follows every edge, so a value a `catch` or
//! a `finally` reads is read. A parameter, a closure's capture and a local a
//! closure captures stay: something outside the statements of the body can read
//! them.
//!
//! A binding's first assignment also declares it, so while a reassignment of it
//! remains the first one stays, read or not: `let s = a; if (c) { s = b; } …`.
//! The writes of a local nothing reads go together or not at all, so that no
//! branch is left empty beside one that still writes.
//!
//! A source binding that names the result of a computation that stays keeps it:
//! `const answer = ask();` computes nothing the bare call does not, and the
//! generated code reads better with the name. No other name is kept: a module's
//! `const LIMIT = 10` its functions read is their constant or a global, and the
//! module body binds a second one nothing reads.
//!
//! # What does nothing else
//!
//! [`Effects::none`] lists it; anything not listed stays. An op without a
//! `side_effect` fact in the op table is no proof: a file write and a date
//! setter have none.
//!
//! * A copy or move of another local **of the same type**. Between two types the
//!   emitter converts, and a conversion can throw: `x!.name` reads `name` from a
//!   copy of `x` that must be present. A local that can be read before it is
//!   bound stays too, since that read is the `ReferenceError`.
//! * A read of a field **stored** by the class that declares it, where no getter
//!   of that name exists in the program. A getter can be on a subclass, and an
//!   interface can be answered by one, so the name alone decides.
//! * A constant.
//! * A list, tuple, set, map or record whose items *fit* ([`Effects::fits`]):
//!   the emitter converts each item to the slot it goes in, so an item has the
//!   slot's type, or the slot is an optional or a union that holds that type, or
//!   an erased one a primitive goes in.
//!   Python hashes a set's items and a map's keys, and only a number, a string
//!   and a boolean are sure to have a hash that runs no source code.
//! * A closure, whose captures fit in the same way. Making it runs none of its
//!   body.
//! * A copy of a list and two lists joined, at the same type; in TypeScript also
//!   a set of a list's items. Spreading any other value runs its iterator.
//! * In TypeScript, a new symbol, a date and an operator on numbers, strings and
//!   booleans ([`Effects::is_js_scalar`]). `1n / 0n` and `"" + symbol` throw, an
//!   object's `valueOf` runs, and Python's `1 / 0` raises.
//! * A `RegExp` whose constant pattern and flags compile.
//! * In TypeScript, a length and a test ([`Effects::only_tests`]) of locals
//!   already read. Python's can call `__len__`, `__eq__` and `__bool__`.
//!
//! An element read stays: a getter of an object literal kept as a record, or a
//! proxy, can answer it.

use std::collections::HashSet;

use smelt_hir::{
    BinOp, Language, PrimitiveCastOp, Symbol, SymbolInterner, Type, TypeId, TypeInterner, UnaryOp,
};
use smelt_stdlib::classes::{StdlibClass, typescript_stdlib_class};

use crate::flow_graph::LocalSet;
use crate::flow_graph::liveness::{Liveness, Point};
use crate::{
    BasicBlock, BodyOwner, Constant, LocalDecl, LocalId, LocalInit, LocalKind, Mir, MirClass,
    MirField, MirInterface, Operand, Place, Rvalue, Statement,
};

/// Drops the unread assignments of one body. Returns whether there were any;
/// dropping one can leave what it read unread.
///
/// `private` are the locals only the body reads.
pub(super) fn drop_unread(
    blocks: &mut [BasicBlock],
    effects: &Effects<'_>,
    liveness: &Liveness,
    private: &LocalSet,
) -> bool {
    let uses = Uses::of(blocks, effects);
    let mut dropped = false;
    for block in blocks {
        let mut unread = Vec::new();
        liveness.walk_back(block, |point, live| {
            if let Point::Statement(index, statement) = point
                && uses
                    .droppable(statement, effects)
                    .is_some_and(|dest| private.contains(dest) && !live.contains(dest))
            {
                unread.push(index);
            }
        });
        // From the last to the first, so the positions left stay right.
        for index in &unread {
            block.statements.remove(*index);
        }
        dropped |= !unread.is_empty();
    }
    dropped
}

/// How the statements and terminators of one body use its locals.
#[derive(Default)]
struct Uses {
    /// The locals something reads.
    read: LocalSet,
    /// The locals something other than a [`Statement::Assign`] writes, which
    /// does not declare them.
    reassigned: LocalSet,
    /// The locals a write that stays gives a value: a computation that does
    /// something, or the name of one's result.
    computed: LocalSet,
    /// The locals that hold the result of a computation that stays, which
    /// temporaries can hand on: `%4 = ask(); %3 = %4;`.
    results: LocalSet,
}

impl Uses {
    /// The uses of the locals of `blocks`.
    fn of(blocks: &[BasicBlock], effects: &Effects<'_>) -> Self {
        let mut uses = Self::default();
        for block in blocks {
            for statement in &block.statements {
                statement.read_locals(|local| {
                    uses.read.insert(local);
                });
                let Some(dest) = statement.defs() else {
                    continue;
                };
                if !matches!(statement, Statement::Assign { .. }) {
                    uses.reassigned.insert(dest);
                }
                match statement.value() {
                    Some(value) if effects.none(dest, value) => {}
                    Some(_) | None => {
                        uses.computed.insert(dest);
                        uses.results.insert(dest);
                    }
                }
            }
            if let Some(terminator) = &block.terminator {
                terminator.read_locals(|local| {
                    uses.read.insert(local);
                });
                if let Some(dest) = terminator.defs() {
                    uses.reassigned.insert(dest);
                    uses.computed.insert(dest);
                    uses.results.insert(dest);
                }
            }
        }
        uses.follow_results(blocks, effects);
        uses
    }

    /// Follows each result through the temporaries that hand it on, up to the
    /// source names it gets.
    fn follow_results(&mut self, blocks: &[BasicBlock], effects: &Effects<'_>) {
        let mut found = true;
        while found {
            found = false;
            for statement in blocks.iter().flat_map(|block| &block.statements) {
                let (Some(dest), Some(value)) = (statement.defs(), statement.value()) else {
                    continue;
                };
                if !self.takes_result(value, effects) {
                    continue;
                }
                if !effects.is_temp(dest) {
                    self.computed.insert(dest);
                } else if !self.results.contains(dest) {
                    self.results.insert(dest);
                    found = true;
                }
            }
        }
    }

    /// The local `statement` writes, if the statement can go once that local is
    /// not live: see the module docs.
    fn droppable(&self, statement: &Statement, effects: &Effects<'_>) -> Option<LocalId> {
        let (dest, value) = match statement {
            Statement::Assign { dest, value } if !self.reassigned.contains(*dest) => (*dest, value),
            Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => (*dest, value),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => return None,
        };
        let some_write_stays = self.computed.contains(dest) && !self.read.contains(dest);
        let names_result = !effects.is_temp(dest) && self.takes_result(value, effects);
        (!some_write_stays && !names_result && effects.none(dest, value)).then_some(dest)
    }

    /// Whether `value` is a temporary that holds the result of a computation
    /// that stays.
    fn takes_result(&self, value: &Rvalue, effects: &Effects<'_>) -> bool {
        let Rvalue::Use(operand) = value else {
            return false;
        };
        operand
            .local()
            .is_some_and(|source| effects.is_temp(source) && self.results.contains(source))
    }
}

/// The fields a read of which only loads a value: see the module docs.
struct StoredFields {
    /// By class and field.
    classes: HashSet<(Symbol, Symbol)>,
    /// By interface and field.
    interfaces: HashSet<(Symbol, Symbol)>,
}

impl StoredFields {
    /// Every field the program's classes and interfaces store, less the names a
    /// getter answers anywhere.
    fn of(
        classes: &[MirClass],
        interfaces: &[MirInterface],
        accessor_fields: &[(Symbol, Symbol)],
    ) -> Self {
        let computed: HashSet<Symbol> = classes
            .iter()
            .flat_map(|class| class.descriptors.iter().map(|descriptor| descriptor.name))
            .chain(accessor_fields.iter().map(|(_, field)| *field))
            .collect();
        let stored = |owner: Symbol, fields: &[MirField]| {
            let names = fields.iter().map(|field| field.name);
            let plain = names.filter(|name| !computed.contains(name));
            plain.map(|name| (owner, name)).collect::<Vec<_>>()
        };
        Self {
            classes: classes
                .iter()
                .flat_map(|class| stored(class.name, &class.fields))
                .collect(),
            interfaces: interfaces
                .iter()
                .flat_map(|interface| stored(interface.name, &interface.fields))
                .collect(),
        }
    }
}

/// What computing a value does, in one body.
pub(super) struct Effects<'a> {
    /// The type table.
    pub(super) types: &'a TypeInterner,
    /// The program's names.
    pub(super) symbols: &'a SymbolInterner,
    /// By position in the program's closures, the types of their captures.
    pub(super) captures: &'a [Vec<TypeId>],
    /// The fields a read of which only loads a value.
    fields: &'a StoredFields,
    /// The body's locals.
    pub(super) locals: &'a [LocalDecl],
    /// The body's language.
    pub(super) language: Language,
    /// The body.
    pub(super) owner: BodyOwner,
}

/// Runs `run` on the blocks of every body, with what computing a value does there
/// and the body's locals whose storage outlives it. Answers whether any run did.
pub(super) fn for_each_body(
    mir: &mut Mir,
    mut run: impl FnMut(&mut [BasicBlock], &Effects<'_>, &[LocalId]) -> bool,
) -> bool {
    let Mir {
        functions,
        closures,
        classes,
        interfaces,
        accessor_fields,
        types,
        symbols,
        ..
    } = mir;
    let fields = StoredFields::of(classes, interfaces, accessor_fields);
    let captures: Vec<Vec<TypeId>> = closures
        .iter()
        .map(|closure| closure.captures.iter().map(|capture| capture.ty).collect())
        .collect();
    let effects = |locals, language, owner| Effects {
        types,
        symbols,
        captures: &captures,
        fields: &fields,
        locals,
        language,
        owner,
    };
    let mut changed = false;
    for function in functions {
        let body = effects(
            &function.locals,
            function.language,
            BodyOwner::Function(function.id),
        );
        changed |= run(&mut function.blocks, &body, &[]);
    }
    for closure in closures {
        let outliving: Vec<LocalId> = closure
            .captures
            .iter()
            .filter_map(|capture| capture.target_local)
            .collect();
        let body = effects(
            &closure.locals,
            closure.language,
            BodyOwner::Closure(closure.id),
        );
        changed |= run(&mut closure.blocks, &body, &outliving);
    }
    changed
}

impl Effects<'_> {
    /// Whether assigning `value` to `dest` does nothing but write `dest`: it
    /// cannot throw, suspend or run source code. See the module docs.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an allowlist: a value not proven to do nothing stays"
    )]
    pub(super) fn none(&self, dest: LocalId, value: &Rvalue) -> bool {
        let Some(decl) = self.local(dest) else {
            return false;
        };
        if matches!(decl.kind, LocalKind::Param { .. }) {
            return false;
        }
        match value {
            Rvalue::Use(Operand::Copy(place) | Operand::Move(place)) => match place {
                Place::Local(source) => self.bound_type(*source) == Some(decl.ty),
                Place::Field { base, field } => self.loads_field(*base, *field),
                Place::Index { .. } | Place::Global { .. } => false,
            },
            Rvalue::Use(Operand::Const(_)) => true,
            Rvalue::List(items) | Rvalue::Tuple(items) | Rvalue::Set(items) => {
                are_constant(items) || self.items_fit(items, decl.ty, value)
            }
            Rvalue::Dict(entries) => self.entries_fit(entries, decl.ty),
            Rvalue::Closure { id, captures } => {
                self.captures.get(id.index()).is_some_and(|slots| {
                    slots.len() == captures.len()
                        && captures
                            .iter()
                            .zip(slots)
                            .all(|(operand, slot)| self.fits(operand, *slot))
                })
            }
            Rvalue::ListCopy { list } => self.is_list_of_type(list, decl.ty),
            Rvalue::ListConcat { left, right } => {
                self.is_list_of_type(left, decl.ty) && self.is_list_of_type(right, decl.ty)
            }
            _ => self.language == Language::TypeScript && self.only_makes_js(value, decl.ty),
        }
    }

    /// Whether `value` is one of the values only TypeScript makes without
    /// running source code, assigned to a local of type `dest_ty`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an allowlist: a value not proven to do nothing stays"
    )]
    fn only_makes_js(&self, value: &Rvalue, dest_ty: TypeId) -> bool {
        match value {
            Rvalue::ListToSet { list } => {
                let item = list
                    .local()
                    .and_then(|local| self.types.get(self.bound_type(local)?));
                matches!(
                    (item, self.types.get(dest_ty)),
                    (Some(Type::List(from)), Some(Type::Set(to))) if from == to
                )
            }
            Rvalue::SymbolUnique { .. } => true,
            Rvalue::SymbolDescribed { description, .. } => self.is_js_scalar(description),
            Rvalue::DateFromValue { value: time } => self.is_js_scalar(time),
            Rvalue::Unary { operand, .. } if self.is_js_scalar(operand) => true,
            Rvalue::Binary { lhs, rhs, .. } if self.is_js_scalar(lhs) && self.is_js_scalar(rhs) => {
                true
            }
            Rvalue::ExternalClassInstance { class, args } => {
                self.symbols.get(*class).and_then(typescript_stdlib_class)
                    == Some(StdlibClass::RegExp)
                    && is_valid_regexp(args)
            }
            _ => self.only_tests(value),
        }
    }

    /// Whether every item of the list, tuple or set `value` fits its slot in a
    /// value of type `ty`.
    fn items_fit(&self, items: &[Operand], ty: TypeId, value: &Rvalue) -> bool {
        match self.types.get(ty) {
            Some(Type::Optional(inner, _)) => self.items_fit(items, *inner, value),
            Some(Type::List(item) | Type::Set(item)) => {
                let hashed = matches!(value, Rvalue::Set(_));
                items.iter().all(|operand| {
                    self.fits(operand, *item) && (!hashed || self.hashes_inertly(operand))
                })
            }
            Some(Type::Tuple(slots)) => {
                slots.len() == items.len()
                    && items
                        .iter()
                        .zip(slots)
                        .all(|(operand, slot)| self.fits(operand, *slot))
            }
            _ => false,
        }
    }

    /// Whether every key and value of a map or record literal fits its slot in
    /// a value of type `ty`.
    fn entries_fit(&self, entries: &[(Operand, Operand)], ty: TypeId) -> bool {
        let constant = entries
            .iter()
            .all(|(key, value)| is_constant(key) && is_constant(value));
        constant
            || match self.types.get(ty) {
                Some(Type::Optional(inner, _)) => self.entries_fit(entries, *inner),
                Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) => {
                    entries.iter().all(|(key, value)| {
                        self.fits(key, *key_ty)
                            && self.hashes_inertly(key)
                            && self.fits(value, *value_ty)
                    })
                }
                _ => false,
            }
    }

    /// Whether `operand` goes into a slot of type `slot` without a conversion
    /// that can throw: a constant, or a bound local of that type or of one the
    /// optional, union or erased `slot` holds as it is.
    fn fits(&self, operand: &Operand, slot: TypeId) -> bool {
        is_constant(operand)
            || operand
                .local()
                .and_then(|local| self.bound_type(local))
                .is_some_and(|ty| self.holds(slot, ty))
    }

    /// Whether a slot of type `slot` holds a value of type `ty` as it is.
    fn holds(&self, slot: TypeId, ty: TypeId) -> bool {
        slot == ty
            || match self.types.get(slot) {
                Some(Type::Optional(inner, _)) => self.holds(*inner, ty),
                Some(Type::Union(arms)) => arms.contains(&ty),
                // Erasing a primitive only tags it.
                Some(Type::Unknown) => matches!(
                    self.types.get(ty),
                    Some(Type::Bool | Type::Int | Type::Float | Type::String)
                ),
                _ => false,
            }
    }

    /// Whether `operand` can be a set's item or a map's key without running
    /// source code. JavaScript compares keys itself; Python asks the key's
    /// `__hash__`, which a list does not have and a class can define.
    fn hashes_inertly(&self, operand: &Operand) -> bool {
        self.language == Language::TypeScript
            || is_constant(operand)
            || self.operand_type(operand).is_some_and(|ty| {
                matches!(
                    ty,
                    Type::Bool | Type::Int | Type::PyInt | Type::Float | Type::String | Type::PyStr
                )
            })
    }

    /// Whether `operand` is a bound list of type `ty`.
    fn is_list_of_type(&self, operand: &Operand, ty: TypeId) -> bool {
        matches!(self.types.get(ty), Some(Type::List(_)))
            && operand
                .local()
                .is_some_and(|local| self.bound_type(local) == Some(ty))
    }

    /// Whether `operand` is a JavaScript number, string, boolean or absent
    /// value, on which no operator throws or runs source code.
    fn is_js_scalar(&self, operand: &Operand) -> bool {
        if let Operand::Const(constant) = operand {
            return match constant {
                Constant::Bool(_)
                | Constant::Int(_)
                | Constant::Float(_)
                | Constant::String(_)
                | Constant::StringUnits(_)
                | Constant::Variant(..)
                | Constant::Undefined
                | Constant::None => true,
                Constant::BigInt(_) | Constant::PyInt(_) | Constant::Symbol(_) => false,
            };
        }
        self.operand_type(operand).is_some_and(|ty| {
            matches!(
                ty,
                Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::Variants(_)
                    | Type::String
            )
        })
    }

    /// The type of the bound local `operand` names directly.
    fn operand_type(&self, operand: &Operand) -> Option<&Type> {
        self.types.get(self.bound_type(operand.local()?)?)
    }

    /// Whether `value` measures or tests locals already read, in a way that
    /// never calls the source's code. A loose `==` between two values does: it
    /// converts an object with its `valueOf`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an allowlist: a value not proven to do nothing stays"
    )]
    fn only_tests(&self, value: &Rvalue) -> bool {
        let mut read_already = true;
        value.reads(|operand| {
            read_already &= matches!(operand, Operand::Const(_))
                || operand
                    .local()
                    .is_some_and(|local| self.bound_type(local).is_some());
        });
        let is_absent = |operand: &Operand| {
            matches!(
                operand,
                Operand::Const(Constant::Undefined | Constant::None)
            )
        };
        read_already
            && match value {
                Rvalue::Len { operand } => {
                    operand.local().is_some_and(|local| self.is_counted(local))
                }
                Rvalue::UnknownIs { .. } => true,
                Rvalue::Unary { op, .. } => *op == UnaryOp::Not,
                Rvalue::PrimitiveCast { op, .. } => *op == PrimitiveCastOp::ToBool,
                Rvalue::Binary { op, lhs, rhs } => match op {
                    BinOp::StrictEq
                    | BinOp::StrictNotEq
                    | BinOp::JsStrictEq
                    | BinOp::JsStrictNotEq => true,
                    BinOp::Eq | BinOp::NotEq => is_absent(lhs) || is_absent(rhs),
                    _ => false,
                },
                _ => false,
            }
    }

    /// Whether the length of `local` is stored with it.
    fn is_counted(&self, local: LocalId) -> bool {
        self.bound_type(local).is_some_and(|ty| {
            matches!(
                self.types.get(ty),
                Some(Type::List(_) | Type::String | Type::Tuple(_))
            )
        })
    }

    /// Whether `base.field` is a field a class of the program stores.
    fn loads_field(&self, base: LocalId, field: Symbol) -> bool {
        self.field_key(base, field)
            .is_some_and(|key| self.fields.classes.contains(&key))
    }

    /// Whether `field` is only a place in the object `base` holds, a class's or
    /// an interface's: reading or writing it touches no other field.
    pub(super) fn is_field_place(&self, base: LocalId, field: Symbol) -> bool {
        self.field_key(base, field).is_some_and(|key| {
            self.fields.classes.contains(&key) || self.fields.interfaces.contains(&key)
        })
    }

    /// `field` by the TypeScript type of the object `base` holds.
    fn field_key(&self, base: LocalId, field: Symbol) -> Option<(Symbol, Symbol)> {
        let ty = self.bound_type(base)?;
        let Some(Type::Class { name, .. }) = self.types.get(ty) else {
            return None;
        };
        (self.language == Language::TypeScript).then_some((*name, field))
    }

    /// Whether `local` holds a tuple, whose items are only places in it.
    pub(super) fn is_tuple(&self, local: LocalId) -> bool {
        self.bound_type(local)
            .is_some_and(|ty| matches!(self.types.get(ty), Some(Type::Tuple(_))))
    }

    /// The type of `local`, unless a read of it can find it unbound.
    fn bound_type(&self, local: LocalId) -> Option<TypeId> {
        let decl = self.local(local)?;
        matches!(decl.init, LocalInit::Definite).then_some(decl.ty)
    }

    /// Whether `local` is a temporary, which has no name in the source.
    fn is_temp(&self, local: LocalId) -> bool {
        self.local(local)
            .is_some_and(|decl| matches!(decl.kind, LocalKind::Temp))
    }

    /// The declaration of `local`.
    fn local(&self, local: LocalId) -> Option<&LocalDecl> {
        self.locals.get(usize::try_from(local.0).ok()?)
    }
}

/// Whether `operand` is a constant.
const fn is_constant(operand: &Operand) -> bool {
    matches!(operand, Operand::Const(_))
}

/// Whether `items` are all constants.
fn are_constant(items: &[Operand]) -> bool {
    items.iter().all(is_constant)
}

/// Whether `new RegExp(..args)` is known not to throw a `SyntaxError`: its
/// pattern and flags are constants the runtime's own engine compiles. A regex
/// literal has the same form, and the parser has already checked it.
fn is_valid_regexp(args: &[Operand]) -> bool {
    let [Operand::Const(Constant::String(pattern)), rest @ ..] = args else {
        return false;
    };
    let flags = match rest {
        [] => "",
        [Operand::Const(Constant::String(flags))] => flags.as_str(),
        _ => return false,
    };
    are_valid_flags(flags) && regress::Regex::with_flags(pattern, flags).is_ok()
}

/// Whether `flags` is a flag string `RegExp` accepts: known flags, each at most
/// once, and not both `u` and `v`.
fn are_valid_flags(flags: &str) -> bool {
    let distinct: HashSet<char> = flags.chars().collect();
    distinct.len() == flags.chars().count()
        && distinct.iter().all(|flag| "dgimsuvy".contains(*flag))
        && !(distinct.contains(&'u') && distinct.contains(&'v'))
}

#[cfg(test)]
mod tests;
