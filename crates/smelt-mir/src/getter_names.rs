//! The property names a getter of the program answers.
//!
//! A read of an erased value, or of a record keyed by name, says nothing about
//! the object behind it, but it names the property. A program has few getters and
//! nearly always spells their names, so `result.nested` is only a read when no
//! getter is called `nested`:
//!
//! * an object literal stores the getter of `{ get size() { … } }` under `size`;
//! * `Object.defineProperty(o, "size", …)` stores one under `size`, unless the
//!   descriptor is a literal without a `get`;
//! * an interface member such a literal computes, and a getter of a class, have
//!   the name of the member.
//!
//! A class's getter that only answers a stored field (`get a() { return this.#a; }`)
//! is read as that field, and nothing tells when it runs, so it is left out.
//!
//! A getter under a computed name or a symbol can answer any read. A number names
//! only a getter whose name reads as one (`get 0() { … }`).
//!
//! A write runs a setter by the same names, or throws where there is only a getter,
//! so it is asked about the names of both ([`GetterNames::accessors`]). There the
//! getter that answers a field counts too: the write of its property throws. Which
//! program code a write may run is asked about the setters alone
//! ([`GetterNames::setters`]): a write that throws runs none.

#![expect(
    clippy::redundant_pub_crate,
    reason = "read by the lowering and by the optimizer, outside this private module"
)]

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use smelt_hir::{
    Body, Descriptor, ExprId, ExprKind, Item, ItemId, Literal, Stmt, Symbol, Type, TypeId,
    TypeInterner,
};
use smelt_stdlib::runtime_symbols::markers::{SMELT_GET, SMELT_SETTER};
use smelt_stdlib::symbol_keys::is_symbol_storage_key;

use crate::{Constant, LocalId, Operand, Place};

/// The key and the value of an entry of an object literal.
type LiteralEntry = (ExprId, ExprId);

/// The property a member read asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadKey {
    /// The one of this name.
    Named(Symbol),
    /// One a number names.
    Number,
    /// One the program computes.
    Computed,
}

impl ReadKey {
    /// The key of an indexed read whose index has type `index`.
    pub(crate) fn of_index(types: &TypeInterner, index: Option<TypeId>) -> Self {
        let is_number = index
            .is_some_and(|ty| matches!(types.get(ty), Some(Type::Int | Type::PyInt | Type::Float)));
        if is_number {
            Self::Number
        } else {
            Self::Computed
        }
    }

    /// The key of an indexed read by `index`, where `local_ty` answers the type of
    /// a local.
    pub(crate) fn of_operand(
        types: &TypeInterner,
        index: &Operand,
        local_ty: impl Fn(LocalId) -> Option<TypeId>,
    ) -> Self {
        match index {
            Operand::Const(Constant::Int(_) | Constant::Float(_) | Constant::PyInt(_)) => {
                Self::Number
            }
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                Self::of_index(types, local_ty(*local))
            }
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => Self::Computed,
        }
    }

    /// The name, when the program spells it.
    pub(crate) const fn name(self) -> Option<Symbol> {
        if let Self::Named(name) = self {
            Some(name)
        } else {
            None
        }
    }
}

/// The names some getters of the program have; see the module docs.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetterNames {
    /// The names a property read of the program spells.
    names: Vec<Symbol>,
    /// Whether one of them reads as a number.
    has_number: bool,
    /// Whether a getter has a name the program does not spell.
    has_computed: bool,
    /// Whether there is a getter at all.
    is_some: bool,
}

impl GetterNames {
    /// Those a record of `krate` can store.
    pub(crate) fn stored(krate: &smelt_hir::Crate) -> Self {
        Spelled::stored(krate, &GETTER).resolve(krate)
    }

    /// The names of the getters and the setters a record of `krate` can store, or a
    /// class of it declares.
    pub(crate) fn accessors(krate: &smelt_hir::Crate) -> Self {
        Self::of_members(krate, &ACCESSOR, &[STATIC_GETTER, STATIC_SETTER], |_| true)
    }

    /// Those of the setters.
    pub(crate) fn setters(krate: &smelt_hir::Crate) -> Self {
        Self::of_members(krate, &SETTER, &[STATIC_SETTER], |member| {
            member.setter.is_some()
        })
    }

    /// Those a record of `krate` can store, or a class of it or its instance has.
    pub(crate) fn declared(krate: &smelt_hir::Crate) -> Self {
        Self::of_members(krate, &GETTER, &[STATIC_GETTER], |member| {
            member.getter.is_some_and(|it| !answers_field(krate, it))
        })
    }

    /// The names of the properties with one of `halves` that a record of `krate` can
    /// store, and of the members of its classes that `counts` or that a static method
    /// answers or takes, named with one of `statics`.
    fn of_members(
        krate: &smelt_hir::Crate,
        halves: &[Half],
        statics: &[&str],
        counts: impl Fn(&Descriptor) -> bool,
    ) -> Self {
        let mut found = Spelled::stored(krate, halves);
        for item in &krate.items {
            if let Item::Class(class) = item {
                for member in class.descriptors.iter().filter(|member| counts(member)) {
                    found.add_symbol(krate, member.name);
                }
                found.add_static(krate, class, statics);
            }
        }
        found.resolve(krate)
    }

    /// Whether there is none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        !self.is_some && !self.has_computed
    }

    /// Whether one of these can be the property `name`.
    #[must_use]
    pub fn may_be(&self, name: Symbol) -> bool {
        self.may_answer(ReadKey::Named(name))
    }

    /// Whether one of these can answer a read of `key`, or a write of it.
    pub(crate) fn may_answer(&self, key: ReadKey) -> bool {
        self.has_computed
            || match key {
                ReadKey::Named(name) => self.names.contains(&name),
                ReadKey::Number => self.has_number,
                ReadKey::Computed => self.is_some,
            }
    }
}

/// A half of an accessor: its marker in a stored accessor, and its key in a property
/// descriptor.
type Half = (&'static str, &'static str);

/// What makes a property one with a getter.
const GETTER: [Half; 1] = [(SMELT_GET, "get")];

/// What makes a property one with a setter.
const SETTER: [Half; 1] = [(SMELT_SETTER, "set")];

/// What makes a property one with an accessor.
const ACCESSOR: [Half; 2] = [GETTER[0], SETTER[0]];

/// What the name of a class's static getter starts with, before the property's.
pub(crate) const STATIC_GETTER: &str = "__smelt_get_";

/// What the name of a class's static setter starts with.
pub(crate) const STATIC_SETTER: &str = "__smelt_set_";

/// Getter names as the source spells them.
#[derive(Debug, Default)]
struct Spelled {
    /// The spellings.
    names: BTreeSet<String>,
    /// Whether some name is not spelled.
    has_computed: bool,
}

impl Spelled {
    /// Those of the properties with one of `halves` a record of `krate` can store.
    fn stored(krate: &smelt_hir::Crate, halves: &[Half]) -> Self {
        let mut found = Self::default();
        for body in &krate.bodies {
            for expr in &body.exprs {
                found.add_stored(body, &expr.kind, halves);
            }
        }
        for (_, field) in &krate.accessor_fields {
            found.add_symbol(krate, *field);
        }
        found
    }

    /// Adds the properties the static methods of `class` named with one of `halves`
    /// answer or take: the class is an object too.
    fn add_static(&mut self, krate: &smelt_hir::Crate, class: &smelt_hir::Class, halves: &[&str]) {
        for item in &class.static_methods {
            let method = usize::try_from(item.0)
                .ok()
                .and_then(|index| krate.items.get(index));
            let Some(Item::Function(function)) = method else {
                continue;
            };
            let name = function.name;
            let spelled = krate.names.get(name).or_else(|| krate.symbols.source(name));
            let property =
                spelled.and_then(|text| halves.iter().find_map(|half| text.strip_prefix(half)));
            if property.is_some() {
                self.add(property);
            }
        }
    }

    /// Adds the name of `symbol`.
    fn add_symbol(&mut self, krate: &smelt_hir::Crate, symbol: Symbol) {
        let spelled = krate.names.get(symbol);
        self.add(spelled.or_else(|| krate.symbols.source(symbol)));
    }

    /// Adds `name`; `None` is one the program computes.
    fn add(&mut self, name: Option<&str>) {
        match name {
            Some(spelled) if !is_symbol_storage_key(spelled) => {
                self.names.insert(spelled.to_owned());
            }
            _ => self.has_computed = true,
        }
    }

    /// Adds the names under which the expression `kind` of `body` stores one of
    /// `halves`.
    fn add_stored(&mut self, body: &Body, kind: &ExprKind, halves: &[Half]) {
        let is_stored = |id| halves.iter().any(|(marker, _)| has_key(body, id, marker));
        if let ExprKind::DefineProperties { descriptors, .. } = kind {
            let Some(entries) = literal_entries(body, *descriptors) else {
                self.has_computed = true;
                return;
            };
            for (key, descriptor) in entries {
                if may_describe(body, *descriptor, halves) {
                    self.add(literal_text(body, *key));
                }
            }
        } else if let ExprKind::DictLit(entries) = kind {
            for (key, value) in entries {
                if is_stored(*value) {
                    self.add(literal_text(body, *key));
                }
            }
        } else if !matches!(
            kind,
            ExprKind::UnknownCast { .. } | ExprKind::TypeAssert { .. }
        ) && kind.child_exprs().into_iter().any(is_stored)
        {
            // It goes somewhere other than a property of a literal.
            self.has_computed = true;
        }
    }

    /// These as the symbols of `krate`.
    fn resolve(&self, krate: &smelt_hir::Crate) -> GetterNames {
        let is_number = |name: &String| name.parse::<f64>().is_ok();
        let symbols = (0..).map(Symbol).map_while(|symbol| {
            let source = krate.symbols.source(symbol)?;
            Some((symbol, krate.names.get(symbol), source))
        });
        GetterNames {
            names: symbols
                .filter(|(_, name, source)| {
                    self.names.contains(*source)
                        || name.is_some_and(|spelled| self.names.contains(spelled))
                })
                .map(|(symbol, ..)| symbol)
                .collect(),
            has_number: self.names.iter().any(is_number),
            has_computed: self.has_computed,
            is_some: self.has_computed || !self.names.is_empty(),
        }
    }
}

/// Whether the getter `item` only answers a field its instance stores: its body is
/// `return this.field;`, and no getter of `krate` answers `field`.
fn answers_field(krate: &smelt_hir::Crate, item: ItemId) -> bool {
    let function = usize::try_from(item.0)
        .ok()
        .and_then(|index| krate.items.get(index));
    let Some(Item::Function(getter)) = function else {
        return false;
    };
    let Some(body) = krate
        .bodies
        .iter()
        .find(|body| Some(body.id) == getter.body)
    else {
        return false;
    };
    let [Stmt::Return(Some(answer))] = body.stmts.as_slice() else {
        return false;
    };
    let Some(ExprKind::Field { receiver, field }) = uncast(body, *answer) else {
        return false;
    };
    let is_stored = krate.items.iter().all(|other| {
        !matches!(other, Item::Class(class)
            if class.descriptors.iter().any(|member| member.name == *field && member.getter.is_some()))
    });
    is_stored && matches!(uncast(body, *receiver), Some(ExprKind::Local(_)))
}

/// The expression `id` of `body` behind its casts.
fn uncast(body: &Body, mut id: ExprId) -> Option<&ExprKind> {
    loop {
        let kind = &body.exprs.get(usize::try_from(id.0).ok()?)?.kind;
        if let ExprKind::UnknownCast { value, .. } | ExprKind::TypeAssert { value } = kind {
            id = *value;
        } else {
            return Some(kind);
        }
    }
}

/// The entries of `id`, when it is a literal of them.
fn literal_entries(body: &Body, id: ExprId) -> Option<&[LiteralEntry]> {
    if let Some(ExprKind::DictLit(entries)) = uncast(body, id) {
        Some(entries)
    } else {
        None
    }
}

/// The text of `id`, when it is a string literal.
fn literal_text(body: &Body, id: ExprId) -> Option<&str> {
    if let Some(ExprKind::Literal(Literal::String(text))) = uncast(body, id) {
        Some(text)
    } else {
        None
    }
}

/// Whether `id` is a literal with an entry called `name`.
fn has_key(body: &Body, id: ExprId, name: &str) -> bool {
    literal_entries(body, id).is_some_and(|entries| {
        entries
            .iter()
            .any(|(key, _)| literal_text(body, *key) == Some(name))
    })
}

/// Whether the property descriptor `id` can have one of `halves`: every one can but
/// a literal that spells its entries and has none of their names.
fn may_describe(body: &Body, id: ExprId, halves: &[Half]) -> bool {
    literal_entries(body, id).is_none_or(|entries| {
        entries.iter().any(|(key, _)| {
            literal_text(body, *key).is_none_or(|text| halves.iter().any(|(_, name)| *name == text))
        })
    })
}
