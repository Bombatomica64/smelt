//! The type parameters of records and classes that no set of Rust types can be the instances
//! of.
//!
//! ```ts
//! interface Nest<T> { value: T; next?: Nest<T[]> }
//! ```
//!
//! A `Nest<string>` holds a `Nest<string[]>`, which holds a `Nest<string[][]>`, and Rust,
//! which lays out one struct for each, would not come to an end. Such a parameter is erased
//! in every use of the type, so an object has one Rust type wherever it is seen.
//!
//! The parameters are the nodes of a graph. A record that holds a type and gives the
//! parameter `q` of it an argument that mentions its own parameter `p` leads from `p` to `q`,
//! and grows when `p` is only a part of that argument. The instances are without end exactly
//! when a growing edge is on a cycle (`proofs/src/Endless.antt`). All parameters of that
//! cycle are erased: one that stayed would have an object seen at two Rust types.
//!
//! A class holds what is in its fields. What its methods answer it does not hold, so
//! `chunk(): Seq<T[]>` leaves `Seq` generic.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::strong_components::{edges_on_cycles, strong_components};
use crate::{Crate, Item, Language, Span, Symbol, Type, TypeId, TypeInterner, TypeParamDef};

#[cfg(test)]
mod tests;

/// Those parameters, by the name of what declares them.
#[derive(Debug, Clone, Default)]
pub struct EndlessParams(BTreeMap<String, Declared>);

/// Those of one declaration.
#[derive(Debug, Clone)]
struct Declared {
    /// Each of them.
    params: Positions,
    /// The type they are erased to: that of any value, in the language that declares them.
    erased: Type,
}

/// Positions in a declaration, each with where the type parameter there is declared.
type Positions = BTreeMap<usize, Span>;

/// A type parameter: what declares it, and its position there.
type Param = (Symbol, usize);

/// Where a parameter leads from and to, and whether it grows on the way.
type Edge = (Param, Param, bool);

/// A type that is extended, with the arguments given to it.
type Extended<'a> = (Symbol, &'a [TypeId]);

impl EndlessParams {
    /// Whether the type parameter declared at `span` is one.
    #[must_use]
    pub fn is_declared_at(&self, span: Span) -> bool {
        self.0
            .values()
            .any(|own| own.params.values().any(|param| *param == span))
    }

    /// Have every type `krate` is given from now on without them.
    pub fn erase_in(&self, krate: &mut Crate) {
        for (name, own) in &self.0 {
            let name = krate.symbols.intern(name);
            let positions: Vec<usize> = own.params.keys().copied().collect();
            let types = &mut krate.types;
            types.erase_params(name, &positions, own.erased.clone());
        }
    }

    /// Add those of `krate`. Answers whether there was one that is not known yet.
    pub fn extend_from(&mut self, krate: &Crate) -> bool {
        let mut is_new = false;
        for ((owner, position), span) in find(krate) {
            if let Some(name) = krate.symbols.get(owner) {
                let known = self.0.entry(name.to_owned());
                let own = known.or_insert_with(|| Declared {
                    params: Positions::new(),
                    erased: any_value_at(krate, span),
                });
                is_new |= own.params.insert(position, span).is_none();
            }
        }
        is_new
    }
}

/// The type of any value in the language of the code at `span`.
fn any_value_at(krate: &Crate, span: Span) -> Type {
    let mut sources = krate.modules.iter().map(|module| &module.source);
    let is_python =
        sources.any(|source| source.file == span.file && source.language == Language::Python);
    if is_python {
        Type::PyValue
    } else {
        Type::Unknown
    }
}

/// The parameters of `krate` without an end of instances, each with where it is declared.
fn find(krate: &Crate) -> Vec<(Param, Span)> {
    let holders: Vec<Holder<'_>> = krate.items.iter().filter_map(Holder::of).collect();
    let mut edges: HashMap<Param, Vec<Param>> = HashMap::new();
    let mut growing = Vec::new();
    for holder in holders.iter().filter(|own| !own.params.is_empty()) {
        for (from, to, grows) in holder.edges(&krate.types) {
            edges.entry(from).or_default().push(to);
            if grows {
                growing.push((from, to));
            }
        }
    }
    if growing.is_empty() {
        return Vec::new();
    }
    let params = || {
        let each = holders.iter().map(|own| (own.name, own.params));
        each.flat_map(|(name, own)| {
            let own = own.iter().enumerate();
            own.map(move |(position, param)| ((name, position), param.span))
        })
    };
    let component = strong_components(params().map(|(param, _)| param), |param| {
        edges.get(&param).cloned().unwrap_or_default()
    });
    let endless: HashSet<usize> = edges_on_cycles(&component, growing)
        .filter_map(|(from, _)| component.get(&from).copied())
        .collect();
    params()
        .filter(|(param, _)| {
            component
                .get(param)
                .is_some_and(|own| endless.contains(own))
        })
        .collect()
}

/// A record or class, and the types of what it holds.
struct Holder<'a> {
    /// Its name.
    name: Symbol,
    /// The type parameters it declares.
    params: &'a [TypeParamDef],
    /// The types of its fields, and of the methods an object of a record holds.
    held: Vec<TypeId>,
    /// What it extends.
    extended: Vec<Extended<'a>>,
}

impl<'a> Holder<'a> {
    /// What `item` declares.
    fn of(item: &'a Item) -> Option<Self> {
        match item {
            Item::Interface(own) => {
                let methods = own.methods.iter().flat_map(|method| {
                    let params = method.params.iter().map(|param| param.ty);
                    params.chain([method.return_ty])
                });
                let fields = own.fields.iter().map(|field| field.ty);
                let extended = own.extends.iter();
                Some(Self {
                    name: own.name,
                    params: &own.type_params,
                    held: fields.chain(methods).chain(own.index).collect(),
                    extended: extended
                        .map(|parent| (parent.parent, parent.args.as_slice()))
                        .collect(),
                })
            }
            Item::Class(own) => Some(Self {
                name: own.name,
                params: &own.type_params,
                held: own.fields.iter().map(|field| field.ty).collect(),
                extended: own
                    .base
                    .map(|base| (base, own.base_args.as_slice()))
                    .into_iter()
                    .collect(),
            }),
            Item::Function(_) | Item::TypeAlias(_) | Item::Const(_) | Item::MutableGlobal(_) => {
                None
            }
        }
    }

    /// Where its parameters lead to, and whether they grow on the way.
    fn edges(&self, types: &TypeInterner) -> Vec<Edge> {
        let mut edges = Vec::new();
        for (parent, args) in &self.extended {
            self.give(types, *parent, args, &mut edges);
        }
        let mut seen = HashSet::new();
        let mut open = self.held.clone();
        while let Some(ty) = open.pop() {
            if !seen.insert(ty) {
                continue;
            }
            let Some(held) = types.get(ty) else {
                continue;
            };
            if let Type::Class { name, args } = held {
                self.give(types, *name, args, &mut edges);
            }
            open.extend(held.children());
        }
        edges
    }

    /// Add to `edges` what `args`, given to the parameters of `target`, mention.
    fn give(&self, types: &TypeInterner, target: Symbol, args: &[TypeId], edges: &mut Vec<Edge>) {
        for (position, arg) in args.iter().enumerate() {
            let mut seen = HashSet::new();
            let mut open = vec![(*arg, false)];
            while let Some((ty, is_part)) = open.pop() {
                if !seen.insert((ty, is_part)) {
                    continue;
                }
                match types.get(ty) {
                    Some(Type::TypeParam { name }) => {
                        let own = self.params.iter().position(|param| param.name == *name);
                        edges
                            .extend(own.map(|own| ((self.name, own), (target, position), is_part)));
                    }
                    // What is read from a type, or has its properties, is no larger than it.
                    Some(made @ (Type::IndexedAccess { .. } | Type::Mapped(_))) => {
                        open.extend(made.children().map(|part| (part, is_part)));
                    }
                    Some(made) => open.extend(made.children().map(|part| (part, true))),
                    None => {}
                }
            }
        }
    }
}
