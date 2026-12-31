//! The type parameters a signature declares for itself.
//!
//! ```ts
//! type Same = <V>(value: V) => V;
//! ```
//!
//! `V` belongs to the type, not to the code around it: each call says anew what it is, and
//! `<U>(value: U) => U` is the same type. While a signature is lowered its parameters are
//! the symbols they are declared by. When the table gets the function type it renames those
//! that [`FunctionType::type_params`] lists to symbols the program does not declare
//! ([`Symbol::own_param`]), so that one signature has one id however it is spelled:
//!
//! - the *position* is that of the first mention, so neither the order of the list nor a
//!   parameter that nothing mentions tells two types apart;
//! - the *height* is 0 where no signature with parameters of its own is inside, and
//!   otherwise one more than the greatest inside. It is counted from the inside: a nested
//!   signature is then the type it is alone.
//!
//! A signature's own parameter therefore never has the symbol of one listed inside it, nor
//! of a declared one, so a type put in for a parameter mentions none that is captured. What
//! is put in may raise the height; interning the result renames the list again, and never
//! what a signature inside lists.

use std::collections::{HashMap, HashSet};

use crate::ids::{Symbol, TypeId};
use crate::item::TypeParamDef;
use crate::ty::{FunctionType, Type, TypeInterner};

/// The mark of a symbol that stands for a signature's own type parameter.
const OWN_PARAM: u32 = 1 << 31;

/// How many bits of such a symbol are the position.
const POSITION_BITS: u32 = 16;

impl Symbol {
    /// The type parameter at `position` of a signature of the given `height`.
    #[must_use]
    pub const fn own_param(height: u32, position: u32) -> Self {
        Self(OWN_PARAM | (height << POSITION_BITS) | position)
    }

    /// Whether this is a type parameter some signature lists, and not one of the program.
    #[must_use]
    pub const fn is_own_param(self) -> bool {
        self.0 & OWN_PARAM != 0
    }

    /// The height of the signature that lists this parameter.
    const fn own_height(self) -> u32 {
        (self.0 & !OWN_PARAM) >> POSITION_BITS
    }
}

/// How a renamed part gets its id: `None` where the table lacks it and may not grow.
pub(crate) trait Table {
    /// The table.
    fn types(&self) -> &TypeInterner;
    /// The id of `ty`.
    fn put(&mut self, ty: Type) -> Option<TypeId>;
}

/// `function` with its own parameters named by height and position; `None` where that is
/// what it has, or it lists none.
pub(crate) fn closed(table: &mut impl Table, function: &FunctionType) -> Option<Closed> {
    if function.type_params.is_empty() {
        return None;
    }
    let types = table.types();
    let names = names(types, function);
    let own: Vec<Symbol> = names.iter().map(|(_, own)| *own).collect();
    if own == function.type_params && names.iter().all(|(name, own)| name == own) {
        return None;
    }
    let mut renamed = HashMap::new();
    for (name, own) in &names {
        let Some(own) = table.put(Type::TypeParam { name: *own }) else {
            return Some(Closed::Absent);
        };
        renamed.insert(*name, own);
    }
    let mut stated = Stated::new(table, &renamed);
    let mut rename = |part: &TypeId| stated.of(*part);
    let params: Option<Vec<TypeId>> = function.params.iter().map(&mut rename).collect();
    let (Some(params), Some(return_ty)) = (params, rename(&function.return_ty)) else {
        return Some(Closed::Absent);
    };
    Some(Closed::As(FunctionType {
        type_params: own,
        params,
        return_ty,
        ..function.clone()
    }))
}

/// The parameters `function` lists and mentions, in the order of their mentions, each with
/// its symbol by height and position.
fn names(types: &TypeInterner, function: &FunctionType) -> Vec<(Symbol, Symbol)> {
    let parts = || function.params.iter().chain([&function.return_ty]);
    let mut mentioned = Found::default();
    for part in parts() {
        mentions(types, *part, &function.type_params, &mut mentioned);
    }
    let mut seen = HashSet::new();
    let heights = parts().map(|part| height(types, *part, &mut seen));
    let height = heights.max().unwrap_or(0);
    let positions = (0..).map(|position| Symbol::own_param(height, position));
    mentioned.params.into_iter().zip(positions).collect()
}

/// What [`closed`] made of a signature.
pub(crate) enum Closed {
    /// The signature with its parameters renamed.
    As(FunctionType),
    /// The table has no type for one of its parts, so none for the signature.
    Absent,
}

/// The parameters a walk over a type has found, in the order of their mentions.
#[derive(Default)]
struct Found {
    /// Each parameter once.
    params: Vec<Symbol>,
    /// What was looked into: the types of a program share most of their parts, so each is
    /// looked into once.
    seen: HashSet<TypeId>,
}

impl Found {
    /// Adds the parameter `name`.
    fn add(&mut self, name: Symbol) {
        if !self.params.contains(&name) {
            self.params.push(name);
        }
    }

    /// Runs `walk` inside a signature that lists parameters: what is asked for differs in
    /// there, and so does what was looked into.
    fn inside(&mut self, walk: impl FnOnce(&mut Self)) {
        let around = std::mem::take(&mut self.seen);
        walk(self);
        self.seen = around;
    }
}

/// Adds those of `listed` that `ty` mentions to `found`.
fn mentions(types: &TypeInterner, ty: TypeId, listed: &[Symbol], found: &mut Found) {
    if !found.seen.insert(ty) {
        return;
    }
    match types.get(ty) {
        Some(Type::TypeParam { name }) => {
            if listed.contains(name) {
                found.add(*name);
            }
        }
        Some(Type::Function(inner)) if inner.type_params.iter().any(|own| listed.contains(own)) => {
            let is_outer = |name: &Symbol| !inner.type_params.contains(name);
            let outer: Vec<Symbol> = listed.iter().copied().filter(is_outer).collect();
            found.inside(|found| {
                for part in inner.params.iter().chain([&inner.return_ty]) {
                    mentions(types, *part, &outer, found);
                }
            });
        }
        Some(other) => {
            for part in other.children() {
                mentions(types, part, listed, found);
            }
        }
        None => {}
    }
}

/// One more than the greatest height of a signature with parameters of its own in `ty`; 0
/// where there is none, or `ty` was `seen` before.
fn height(types: &TypeInterner, ty: TypeId, seen: &mut HashSet<TypeId>) -> u32 {
    if !seen.insert(ty) {
        return 0;
    }
    match types.get(ty) {
        // What is inside it is lower.
        Some(Type::Function(FunctionType { type_params, .. })) if !type_params.is_empty() => {
            type_params.first().map_or(0, |own| own.own_height() + 1)
        }
        Some(other) => {
            let parts = other.children().map(|part| height(types, part, seen));
            parts.max().unwrap_or(0)
        }
        None => 0,
    }
}

/// Types with the type `given` has for each parameter in its place.
struct Stated<'a, T> {
    /// Where the parts come from.
    table: &'a mut T,
    /// The types by parameter.
    given: &'a HashMap<Symbol, TypeId>,
    /// What each type looked into became.
    done: HashMap<TypeId, TypeId>,
}

impl<'a, T: Table> Stated<'a, T> {
    /// No type looked into yet.
    fn new(table: &'a mut T, given: &'a HashMap<Symbol, TypeId>) -> Self {
        let done = HashMap::new();
        Self { table, given, done }
    }

    /// `ty` so; `None` where the table lacks it.
    fn of(&mut self, ty: TypeId) -> Option<TypeId> {
        if let Some(done) = self.done.get(&ty) {
            return Some(*done);
        }
        let Some(kind) = self.table.types().get(ty) else {
            return Some(ty);
        };
        if let Type::TypeParam { name } = kind {
            return Some(self.given.get(name).copied().unwrap_or(ty));
        }
        let kind = kind.clone();
        let outer = kind.given_inside(self.given);
        let stated = if let Some(outer) = outer {
            let mut inside = Stated::new(self.table, &outer);
            kind.try_map_children(|part| inside.of(part))
        } else {
            kind.try_map_children(|part| self.of(part))
        }?;
        let id = if stated == kind {
            ty
        } else {
            self.table.put(stated)?
        };
        self.done.insert(ty, id);
        Some(id)
    }
}

/// Adds the parameters that `ty` mentions and no signature in it lists to `found`; `listed`
/// are those of the signatures around it.
fn free(types: &TypeInterner, ty: TypeId, listed: &[Symbol], found: &mut Found) {
    if !found.seen.insert(ty) {
        return;
    }
    match types.get(ty) {
        Some(Type::TypeParam { name }) => {
            if name.is_own_param() && !listed.contains(name) {
                found.add(*name);
            }
        }
        Some(Type::Function(inner)) if !inner.type_params.is_empty() => {
            let around = [listed, &inner.type_params].concat();
            found.inside(|found| {
                for part in inner.params.iter().chain([&inner.return_ty]) {
                    free(types, *part, &around, found);
                }
            });
        }
        Some(other) => {
            for part in other.children() {
                free(types, part, listed, found);
            }
        }
        None => {}
    }
}

/// The type parameters `declared` that a value of the declaration's type lists as its own.
///
/// One with a constraint is that constraint there, and one the source does not write is the
/// erased value.
#[must_use]
pub fn listed(declared: &[TypeParamDef]) -> Vec<Symbol> {
    let own = declared
        .iter()
        .filter(|param| param.constraint.is_none() && param.implicit_param.is_none());
    own.map(|param| param.name).collect()
}

impl TypeInterner {
    /// The parameters `ty` mentions that no signature inside it lists: a value has a type
    /// with none, since the parameters of its own signature are given at each call.
    #[must_use]
    pub fn unlisted_own_params(&self, ty: TypeId) -> Vec<Symbol> {
        let mut found = Found::default();
        free(self, ty, &[], &mut found);
        found.params
    }

    /// The symbols the parameters `function` lists have in its type, by those it is written
    /// with.
    #[must_use]
    pub fn own_names(&self, function: &FunctionType) -> Vec<(Symbol, Symbol)> {
        names(self, function)
    }

    /// `ty` as a value of it is stored: a function value is not generic, so its signature
    /// lists nothing, and a parameter one listed is the same one wherever it is mentioned.
    /// `names` has the symbol in the signature for each parameter that a body or a reader
    /// of the signature names otherwise; `known` has what was asked before.
    pub fn stored_signature(
        &mut self,
        ty: TypeId,
        names: &HashMap<Symbol, Symbol>,
        known: &mut HashMap<TypeId, TypeId>,
    ) -> TypeId {
        if let Some(known) = known.get(&ty) {
            return *known;
        }
        let Some(kind) = self.get(ty).cloned() else {
            return ty;
        };
        let mut stored = kind.clone();
        if let Type::TypeParam { name } = &mut stored {
            *name = names.get(name).copied().unwrap_or(*name);
        } else if let Type::Function(function) = &mut stored {
            function.type_params.clear();
        }
        let mut part = |part| Some(self.stored_signature(part, names, known));
        let stored = stored.try_map_children(&mut part).unwrap_or(stored);
        let id = if stored == kind {
            ty
        } else {
            self.intern(stored)
        };
        known.insert(ty, id);
        id
    }

    /// The signature `function` is where its own type parameters are `given`, in the order
    /// it lists them: what a call of it takes and answers, or a body written for it has.
    #[must_use]
    pub fn opened(&mut self, function: &FunctionType, given: &[TypeId]) -> FunctionType {
        let given = function
            .type_params
            .iter()
            .copied()
            .zip(given.iter().copied());
        let given: HashMap<Symbol, TypeId> = given.collect();
        let mut inside = Stated::new(self, &given);
        let mut stated = |part: &TypeId| inside.of(*part).unwrap_or(*part);
        FunctionType {
            type_params: Vec::new(),
            params: function.params.iter().map(&mut stated).collect(),
            return_ty: stated(&function.return_ty),
            ..function.clone()
        }
    }
}

impl Type {
    /// What is put in for type parameters inside this type: `None` for `given` itself, and
    /// otherwise that without the parameters this signature lists.
    fn given_inside(&self, given: &HashMap<Symbol, TypeId>) -> Option<HashMap<Symbol, TypeId>> {
        let Self::Function(FunctionType { type_params, .. }) = self else {
            return None;
        };
        if type_params.iter().all(|own| !given.contains_key(own)) {
            return None;
        }
        let outer = given.iter().filter(|(name, _)| !type_params.contains(name));
        Some(outer.map(|(name, value)| (*name, *value)).collect())
    }
}

#[cfg(test)]
mod tests;
